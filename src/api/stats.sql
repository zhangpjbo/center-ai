WITH filtered AS MATERIALIZED (
    SELECT r.*,
        coalesce((coalesce(usage->'tokens',usage)->>'input_tokens')::bigint,0) AS input_tokens,
        coalesce((coalesce(usage->'tokens',usage)->>'output_tokens')::bigint,0) AS output_tokens,
        coalesce((coalesce(usage->'tokens',usage)->>'cache_read_tokens')::bigint,0) AS cache_read_tokens,
        coalesce((coalesce(usage->'tokens',usage)->>'cache_write_tokens')::bigint,0) AS cache_write_tokens,
        CASE WHEN elapsed_ms>coalesce(ttfb_ms,0) AND coalesce((coalesce(usage->'tokens',usage)->>'output_tokens')::bigint,0)>0 THEN (coalesce(usage->'tokens',usage)->>'output_tokens')::numeric*1000/(elapsed_ms-coalesce(ttfb_ms,0)) END AS tps
    FROM requests r
    WHERE ($1::uuid IS NULL OR user_id=$1) AND created_at>=$2 AND created_at<$3
        AND ($4::text IS NULL OR model=$4) AND ($5::text IS NULL OR status=$5)
        AND ($6::uuid IS NULL OR api_key_id=$6)
        AND ($7::uuid IS NULL OR EXISTS(SELECT 1 FROM request_attempts a WHERE a.request_id=r.id AND a.channel_id=$7))
), totals AS (
    SELECT count(*) AS requests,count(*) FILTER(WHERE status='succeeded') AS succeeded,
        coalesce(sum(billed_micros),0) AS billed_micros,coalesce(sum(cost_micros),0) AS cost_micros,
        coalesce(sum(input_tokens),0) AS input_tokens,coalesce(sum(output_tokens),0) AS output_tokens,
        coalesce(sum(cache_read_tokens),0) AS cache_read_tokens,coalesce(sum(cache_write_tokens),0) AS cache_write_tokens,
        avg(ttfb_ms) AS ttfb_ms,count(ttfb_ms) AS ttfb_count,avg(tps) AS avg_tps,sum(tps) AS tps_sum,count(tps) AS tps_count,avg(elapsed_ms) AS elapsed_ms,
        count(*) FILTER(WHERE status IN ('reserved','streaming')) AS active,
        percentile_cont(0.5) WITHIN GROUP(ORDER BY ttfb_ms) AS p50_ms,
        percentile_cont(0.95) WITHIN GROUP(ORDER BY ttfb_ms) AS p95_ms,
        percentile_cont(0.99) WITHIN GROUP(ORDER BY ttfb_ms) AS p99_ms
    FROM filtered
), daily AS (
    SELECT to_char(created_at AT TIME ZONE $8,'YYYY-MM-DD') AS date,count(*) AS requests,
        count(*) FILTER(WHERE status='succeeded') AS succeeded,sum(billed_micros) AS billed_micros,
        sum(cost_micros) AS cost_micros,sum(input_tokens) AS input_tokens,sum(output_tokens) AS output_tokens,
        sum(cache_read_tokens) AS cache_read_tokens,sum(cache_write_tokens) AS cache_write_tokens,avg(ttfb_ms) AS ttfb_ms,count(ttfb_ms) AS ttfb_count,avg(tps) AS avg_tps,sum(tps) AS tps_sum,count(tps) AS tps_count
    FROM filtered GROUP BY 1 ORDER BY 1
), models AS (
    SELECT model,count(*) AS requests,count(*) FILTER(WHERE status='succeeded') AS succeeded,
        sum(billed_micros) AS billed_micros,sum(cost_micros) AS cost_micros,
        sum(input_tokens) AS input_tokens,sum(output_tokens) AS output_tokens,sum(cache_read_tokens) AS cache_read_tokens,sum(cache_write_tokens) AS cache_write_tokens,avg(ttfb_ms) AS ttfb_ms,avg(tps) AS avg_tps
    FROM filtered GROUP BY model ORDER BY billed_micros DESC,model
) , daily_models AS (
    SELECT to_char(created_at AT TIME ZONE $8,'YYYY-MM-DD') AS date,model,sum(billed_micros) AS billed_micros,count(*) AS requests
    FROM filtered GROUP BY 1,2 ORDER BY 1,2
), keys AS (
    SELECT api_key_id,max(k.name) AS name,count(*) AS requests,
        sum(r.billed_micros) AS billed_micros,sum(input_tokens) AS input_tokens,sum(output_tokens) AS output_tokens,sum(cache_read_tokens) AS cache_read_tokens,sum(cache_write_tokens) AS cache_write_tokens,count(*) FILTER(WHERE r.status='succeeded') AS succeeded,avg(ttfb_ms) AS ttfb_ms,avg(tps) AS avg_tps
    FROM filtered r LEFT JOIN api_keys k ON k.id=r.api_key_id GROUP BY api_key_id ORDER BY billed_micros DESC
), users AS (
    SELECT r.user_id,max(u.name) AS name,count(*) AS requests,sum(r.billed_micros) AS billed_micros,sum(r.cost_micros) AS cost_micros,sum(input_tokens) AS input_tokens,sum(output_tokens) AS output_tokens,sum(cache_read_tokens) AS cache_read_tokens,sum(cache_write_tokens) AS cache_write_tokens,count(*) FILTER(WHERE r.status='succeeded') AS succeeded,avg(ttfb_ms) AS ttfb_ms,avg(tps) AS avg_tps
    FROM filtered r JOIN users u ON u.id=r.user_id GROUP BY r.user_id ORDER BY billed_micros DESC
), channels AS (
    SELECT a.channel_id,max(c.name) AS name,count(*) AS attempts,count(DISTINCT a.request_id) AS requests,
        sum(a.cost_micros) AS cost_micros,avg(a.elapsed_ms) AS elapsed_ms,
        count(*) FILTER(WHERE a.status_code BETWEEN 200 AND 299 AND a.error_code IS NULL) AS succeeded,
        count(DISTINCT a.request_id) FILTER(WHERE a.status_code BETWEEN 200 AND 299 AND a.error_code IS NULL) AS request_successes,
        coalesce(sum(r.input_tokens) FILTER(WHERE a.attempt=last_attempt.n),0) AS input_tokens,
        coalesce(sum(r.output_tokens) FILTER(WHERE a.attempt=last_attempt.n),0) AS output_tokens,
        coalesce(sum(r.cache_read_tokens) FILTER(WHERE a.attempt=last_attempt.n),0) AS cache_read_tokens,
        coalesce(sum(r.cache_write_tokens) FILTER(WHERE a.attempt=last_attempt.n),0) AS cache_write_tokens,
        avg(r.ttfb_ms) FILTER(WHERE a.attempt=last_attempt.n) AS ttfb_ms,
        avg(r.tps) FILTER(WHERE a.attempt=last_attempt.n) AS avg_tps,
        percentile_cont(0.95) WITHIN GROUP(ORDER BY r.ttfb_ms) FILTER(WHERE a.attempt=last_attempt.n) AS p95_ms
    FROM request_attempts a JOIN filtered r ON r.id=a.request_id LEFT JOIN channels c ON c.id=a.channel_id
    CROSS JOIN LATERAL(SELECT max(x.attempt) AS n FROM request_attempts x WHERE x.request_id=a.request_id) last_attempt
    GROUP BY a.channel_id ORDER BY cost_micros DESC
), heatmap AS (
    SELECT extract(isodow FROM created_at AT TIME ZONE $8)::integer AS weekday,
        extract(hour FROM created_at AT TIME ZONE $8)::integer AS hour,count(*) AS requests,sum(billed_micros) AS billed_micros
    FROM filtered GROUP BY 1,2 ORDER BY 1,2
) , probe_stats AS (
    SELECT channel_id,count(*) AS probes,count(*) FILTER(WHERE ok) AS probes_succeeded,avg(elapsed_ms) AS probe_latency_ms
    FROM channel_probes WHERE created_at>=$2 AND created_at<$3 AND ($7::uuid IS NULL OR channel_id=$7) GROUP BY channel_id
), health AS (
    SELECT c.id AS channel_id,c.name,coalesce(ch.requests,0) AS requests,coalesce(ch.request_successes,0) AS request_successes,
        coalesce(p.probes,0) AS probes,coalesce(p.probes_succeeded,0) AS probe_successes,p.probe_latency_ms,
        (coalesce(ch.request_successes,0)+coalesce(p.probes_succeeded,0))::numeric/nullif(coalesce(ch.requests,0)+coalesce(p.probes,0),0) AS health_ratio
    FROM public.channels c LEFT JOIN channels ch ON ch.channel_id=c.id
    LEFT JOIN probe_stats p ON p.channel_id=c.id WHERE c.deleted_at IS NULL AND ($7::uuid IS NULL OR c.id=$7)
) , request_hours AS (
    SELECT a.channel_id,date_trunc('hour',r.created_at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS hour,
        count(DISTINCT r.id) AS requests,count(DISTINCT r.id) FILTER(WHERE a.status_code BETWEEN 200 AND 299 AND a.error_code IS NULL) AS request_successes,avg(r.ttfb_ms) AS ttfb_ms
    FROM filtered r JOIN request_attempts a ON a.request_id=r.id
    WHERE r.created_at>=now()-interval '24 hours' GROUP BY 1,2
), probe_hours AS (
    SELECT channel_id,date_trunc('hour',created_at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS hour,
        count(*) AS probes,count(*) FILTER(WHERE ok) AS probe_successes
    FROM channel_probes WHERE created_at>=$2 AND created_at<$3 AND created_at>=now()-interval '24 hours' AND ($7::uuid IS NULL OR channel_id=$7) GROUP BY 1,2
), health_hourly AS (
    SELECT coalesce(r.channel_id,p.channel_id) AS channel_id,coalesce(r.hour,p.hour) AS hour,
        coalesce(r.requests,0) AS requests,coalesce(r.request_successes,0) AS request_successes,
        coalesce(p.probes,0) AS probes,coalesce(p.probe_successes,0) AS probe_successes,r.ttfb_ms
    FROM request_hours r FULL JOIN probe_hours p ON p.channel_id=r.channel_id AND p.hour=r.hour
), model_health_hourly AS (
    SELECT model,date_trunc('hour',created_at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS hour,
        count(*) FILTER(WHERE status IN ('succeeded','failed','cancelled','uncertain')) AS requests,
        count(*) FILTER(WHERE status='succeeded') AS succeeded,
        count(*) FILTER(WHERE status IN ('failed','cancelled','uncertain')) AS failed,
        avg(ttfb_ms) FILTER(WHERE status='succeeded') AS ttfb_ms
    FROM requests
    WHERE created_at>=date_trunc('hour',now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'-interval '23 hours'
        AND status IN ('succeeded','failed','cancelled','uncertain')
        AND ($4::text IS NULL OR model=$4)
    GROUP BY 1,2
), errors AS (
    SELECT coalesce(error_code,status) AS code,count(*) AS requests
    FROM filtered WHERE status IN ('failed','cancelled','uncertain') GROUP BY 1 ORDER BY 2 DESC
)
SELECT jsonb_build_object(
    'summary',(SELECT to_jsonb(t) FROM totals t),
    'daily',coalesce((SELECT jsonb_agg(d) FROM daily d),'[]'::jsonb),
    'daily_models',coalesce((SELECT jsonb_agg(dm) FROM daily_models dm),'[]'::jsonb),
    'models',coalesce((SELECT jsonb_agg(m) FROM models m),'[]'::jsonb),
    'keys',coalesce((SELECT jsonb_agg(k) FROM keys k),'[]'::jsonb),
    'users',coalesce((SELECT jsonb_agg(u) FROM users u),'[]'::jsonb),
    'channels',coalesce((SELECT jsonb_agg(c) FROM channels c),'[]'::jsonb),
    'heatmap',coalesce((SELECT jsonb_agg(h) FROM heatmap h),'[]'::jsonb),
    'health_hourly',coalesce((SELECT jsonb_agg(h) FROM health_hourly h),'[]'::jsonb),
    'model_health_hourly',coalesce((SELECT jsonb_agg(mh) FROM model_health_hourly mh),'[]'::jsonb),
    'health',coalesce((SELECT jsonb_agg(h) FROM health h),'[]'::jsonb),
    'errors',coalesce((SELECT jsonb_agg(e) FROM errors e),'[]'::jsonb),
    'from',$2::timestamptz,'to',$3::timestamptz,'timezone',$8::text
)
