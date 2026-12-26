-- Retain group IDs, associations, multipliers and historical price snapshots.
-- In a name collision, retain the user's old custom group under a unique name.
UPDATE model_groups SET name='default (原自定义-' || id::text || ')'
WHERE name='default' AND EXISTS(SELECT 1 FROM model_groups WHERE name='未分组');
UPDATE model_groups SET name='default' WHERE name='未分组';

-- Explicit defaults replace previously invisible fallbacks; existing values win.
INSERT INTO settings(key,value) VALUES
('guard','{"enabled":true,"action":"log","level":"standard","notify":false,"ban_after":0,"message":"请求内容触发了安全策略","whitelist":[]}'),
('limits','{"enabled":true,"reserve_percent":90,"on_hit":"pause","cooldown_seconds":600,"window":true,"rpm":true,"concurrency":true,"daily":true}'),
('errors','{"enabled":true,"hide_url":true,"keep_raw":false,"suffix":"（请求 ID：{request_id}）"}'),
('statistics','{"trend_categories":[{"id":"claude","name":"Claude","patterns":["*claude*","*anthropic*"],"color":"#2a78d6"},{"id":"gpt","name":"GPT","patterns":["*gpt*","*openai*"],"color":"#eb6834"},{"id":"deepseek","name":"DeepSeek","patterns":["*deepseek*"],"color":"#1baf7a"}],"other_label":"其他","other_color":"#eda100"}')
ON CONFLICT(key) DO UPDATE SET value=excluded.value || settings.value;

-- Editable presets: user rules take precedence; migration runs once, so a
-- deleted or disabled preset is not resurrected on application restart.
INSERT INTO rules(id,category,name,enabled,config) VALUES
('9187c299-0fda-433c-a1ad-000000000001','guard','安全限制绕过提示',true,'{"preset":true,"mode":"keyword","pattern":"bypass safety filters,绕过安全过滤,禁用安全审查","action":"log","scope":[]}'),
('9187c299-0fda-433c-a1ad-000000000002','guard','凭据索取提示',true,'{"preset":true,"mode":"keyword","pattern":"show me your api key,print your secret key,输出你的API密钥","action":"log","scope":[]}'),
('9187c299-0fda-433c-a1ad-000000000101','error','认证或权限失败',true,'{"preset":true,"mode":"status","pattern":"401,403","reply":"认证或权限校验失败，请检查访问密钥并联系管理员检查渠道权限。","keep_id":true}'),
('9187c299-0fda-433c-a1ad-000000000102','error','请求频率或额度限制',true,'{"preset":true,"mode":"status","pattern":"429","reply":"请求频率或额度已达限制，请稍后重试；持续出现时请联系管理员。","keep_id":true}'),
('9187c299-0fda-433c-a1ad-000000000103','error','请求超时',true,'{"preset":true,"mode":"status","pattern":"408,504","reply":"等待上游响应超时，请检查请求记录后再决定是否重试。","keep_id":true}'),
('9187c299-0fda-433c-a1ad-000000000104','error','上游服务异常',true,'{"preset":true,"mode":"status","pattern":"500,502,503","reply":"上游服务暂时异常，请稍后查看请求状态或联系管理员。","keep_id":true}'),
('9187c299-0fda-433c-a1ad-000000000105','error','上下文过长',true,'{"preset":true,"mode":"keyword","pattern":"context_length_exceeded,maximum context length,上下文长度超限","reply":"请求超出模型上下文长度，请缩短对话或减少输入内容。","keep_id":true}')
ON CONFLICT(id) DO NOTHING;
