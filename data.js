'use strict';
/* Collections are populated exclusively with authenticated API results. */
let NOW = new Date(), ME = '';
const pad = n => String(n).padStart(2, '0');
const mmdd = d => pad(d.getMonth() + 1) + '-' + pad(d.getDate());
const hms = d => pad(d.getHours()) + ':' + pad(d.getMinutes()) + ':' + pad(d.getSeconds());
const ymd = d => d.getFullYear() + '-' + mmdd(d);
const DEFAULT_TRENDS={trend_categories:[{id:'claude',name:'Claude',patterns:['*claude*','*anthropic*'],color:'#2a78d6'},{id:'gpt',name:'GPT',patterns:['*gpt*','*openai*'],color:'#eb6834'},{id:'deepseek',name:'DeepSeek',patterns:['*deepseek*'],color:'#1baf7a'}],other_label:'其他',other_color:'#eda100'};
const FAMILIES=[];
const chartColor=c=>/^#[0-9a-f]{6}$/i.test(c)?c:`var(${c})`;
function modelPatternMatches(pattern,name){
  const p=pattern.toLowerCase(),n=name.toLowerCase();let i=0,j=0,star=-1,mark=0;
  while(i<n.length){if(j<p.length&&(p[j]==='?'||p[j]===n[i])){i++;j++;}else if(p[j]==='*'){star=j++;mark=i;}else if(star>=0){j=star+1;i=++mark;}else return false;}
  while(p[j]==='*')j++;return j===p.length;
}
const PROTO = {anthropic:'Anthropic',openai:'OpenAI 兼容',gemini:'Gemini'};
const MODEL_CAP_LIST = [['stream','流式'],['tools','工具'],['vision','图片输入'],['reasoning','推理'],['cache','缓存'],['audio','音频']];
const formatEvery = s => {
  const n = Number(s || 0);
  if (n >= 86400 && n % 86400 === 0) return `每 ${n / 86400} 天`;
  if (n >= 3600 && n % 3600 === 0) return `每 ${n / 3600} 小时`;
  if (n >= 60 && n % 60 === 0) return `每 ${n / 60} 分钟`;
  return `每 ${n} 秒`;
};
const DAYS=[], GROUPS=[], CHANNELS=[], MODELS=[], USERS=[], KEYS=[], CODES=[], WALLET=[], LOGS=[], HOURLY=[], PROXIES=[], TASKS=[], ANNOUNCES=[], REALTIME=[], LIMIT_EVENTS=[], ERR_RULES=[], GUARD_RULES=[], LEDGER=[], ORDERS=[];
const HEALTH={}, MODEL_HEALTH={}, MODEL_LIMIT={};
const PAY={alipay:false,wechat:false,stripe:false};
const GUARD={on:true,action:'log',level:'standard',notify:false,banAfter:0,message:'请求内容触发了安全策略',whitelist:[]};
const LIMITG={on:true,reserve:90,onHit:'pause',cooldown:10,items:{window:true,rpm:true,conc:true,daily:true}};
const ERRMSG={on:true,hideUrl:true,keepRaw:false,suffix:'（请求 ID：{request_id}）',note:'基础脱敏始终生效，自定义规则优先，预置规则兜底；各自按状态码、关键词和正则匹配。'};
const chan = id => CHANNELS.find(c=>c.id===id);
const proxyOf = id => PROXIES.find(p=>p.id===id);
const proxyUse = id => CHANNELS.filter(c=>c.proxy===id).length;
const hm = value => {const [hour,minute]=String(value).split(':').map(Number);return hour*60+minute;};
function schedOpenAt(c,date) {
  const sc=c.sched;if(!sc?.on)return true;
  const parts=new Intl.DateTimeFormat('en-US',{timeZone:sc.timezone||'Asia/Shanghai',hour12:false,hour:'2-digit',minute:'2-digit',weekday:'short'}).formatToParts(date);
  const part=name=>parts.find(p=>p.type===name)?.value;
  const minute=(+part('hour')%24)*60 + +part('minute'),from=hm(sc.from),to=hm(sc.to);
  let day=['Sun','Mon','Tue','Wed','Thu','Fri','Sat'].indexOf(part('weekday'));
  if(from>to&&minute<to)day=(day+6)%7;
  if(sc.days==='work'&&[0,6].includes(day)||sc.days==='weekend'&&![0,6].includes(day))return false;
  return from<to?minute>=from&&minute<to:from>to&&(minute>=from||minute<to);
}
const schedOpen=c=>schedOpenAt(c,new Date());
const isCooling=until=>Date.parse(until)>Date.now();
const upstreamKeyUsable=k=>k.enabled&&!isCooling(k.cooldownUntil);
const chStatus=c=>!c.enabled?'off':!schedOpen(c)?'sched':isCooling(c.cooldownUntil)?'cooldown':c.status;
const chUsable=c=>!!c&&c.enabled&&schedOpen(c)&&!isCooling(c.cooldownUntil)&&(!c.proxy||proxyOf(c.proxy)?.on)&&c.keys.some(upstreamKeyUsable);
const chUsableAt=(c,date)=>c.enabled&&schedOpenAt(c,date);
const chRoutes=cid=>{const out=[];for(const m of MODELS)(m.routes||[]).forEach((tier,ti)=>tier.forEach(r=>{if(r.channel_id===cid)out.push({model:m.name,tier:ti,upstream_model:r.upstream_model,weight:r.weight});}));return out;};
const modelRouteOf=(modelName,cid)=>{const m=MODELS.find(x=>x.name===modelName);if(!m)return null;for(const tier of m.routes||[])for(const r of tier)if(r.channel_id===cid)return r;return null;};
const chLoad=c=>c.concurrency*(c.load||1);
const groupOf=model=>GROUPS.find(g=>g.id===model?.groupId||g.name===model?.group)||{name:model?.group||'default',rate:model?.rate??1,note:''};

function extractReasoningEffort(meta){
  if(!meta||typeof meta!=='object')return '';
  if(typeof meta.reasoning_effort==='string'&&meta.reasoning_effort.trim())return meta.reasoning_effort.trim();
  const req=meta.request_body;
  if(!req||typeof req!=='object')return '';
  if(typeof req.reasoning?.effort==='string'&&req.reasoning.effort.trim())return req.reasoning.effort.trim().toLowerCase();
  if(typeof req.reasoning_effort==='string'&&req.reasoning_effort.trim())return req.reasoning_effort.trim().toLowerCase();
  if(typeof req.output_config?.effort==='string'&&req.output_config.effort.trim())return req.output_config.effort.trim().toLowerCase();
  if(req.thinking&&typeof req.thinking==='object'&&typeof req.thinking.type==='string'&&req.thinking.type.trim()){
    const t=req.thinking.type.trim().toLowerCase();
    if(t==='enabled'&&Number(req.thinking.budget_tokens)>0)return `budget:${Number(req.thinking.budget_tokens)}`;
    return t;
  }
  const tc=req.generationConfig?.thinkingConfig||req.generationConfig?.thinking_config||req.generation_config?.thinking_config;
  if(tc&&typeof tc==='object'){
    const lvl=tc.thinkingLevel||tc.thinking_level;
    if(typeof lvl==='string'&&lvl.trim())return lvl.trim().toLowerCase();
    const budget=tc.thinkingBudget??tc.thinking_budget;
    if(budget!=null&&Number.isFinite(Number(budget))){
      const n=Number(budget);
      return n===0?'off':n<0?'auto':`budget:${n}`;
    }
  }
  return '';
}
function safeBackgroundUrl(value){
  try{const url=new URL(value,location.origin);if(!['http:','https:'].includes(url.protocol)||url.username||url.password||/[\x00-\x1f]/.test(value))return null;if(String(value).startsWith('/')&&(url.origin!==location.origin||!/^\/api\/assets\/[a-f0-9-]+$/.test(url.pathname)))return null;return url.href;}catch(_){return null;}
}
const D={
  settings:{},preferences:{},assets:[],stats:null,periods:{},wallet:null,errorHistory:[],limitEvents:[],notifications:{items:[],unread:0},
  raw:{users:[],keys:[],channels:[],models:[],groups:[],proxies:[],logs:[],rules:[],announcements:[],jobs:[],codes:[]},
  replace(target,values){target.splice(0,target.length,...values);},
  dollars(micros){return Number(micros||0)/1e6;},
  date(iso){return iso?new Date(new Date(iso).toLocaleString('en-US',{timeZone:this.settings.site?.timezone||'Asia/Shanghai'})):null;},
  time(iso){const date=this.date(iso);return date?`${ymd(date)} ${hms(date)}`:'从未';},
  trendConfig(){return this.settings.statistics||DEFAULT_TRENDS;},
  defaultModelCapabilities(){
    const saved=this.settings.site?.default_model_capabilities;
    const allowed=new Set(MODEL_CAP_LIST.map(([k])=>k));
    return Array.isArray(saved)?saved.filter(k=>allowed.has(k)):['stream','tools'];
  },
  configureTrends(){const c=this.trendConfig();this.replace(FAMILIES,[...c.trend_categories.map(g=>({k:'trend_'+g.id,name:g.name,c:g.color,patterns:g.patterns})),{k:'trend_other',name:c.other_label,c:c.other_color,patterns:[]}]);},
  family(name){return FAMILIES.find(g=>g.patterns.some(p=>modelPatternMatches(p,name)))?.k||'trend_other';},
  emptyTrends(){return Object.fromEntries(FAMILIES.map(g=>[g.k,0]));},
  user(r){return {raw:r,id:r.id,name:r.name,email:r.email,roleCode:r.role,role:r.role==='admin'?'管理员':'用户',on:r.enabled,balance:this.dollars(r.balance_micros-r.reserved_micros),reserved:this.dollars(r.reserved_micros),month:0,last:'—',concurrency:r.concurrency,budget:this.dollars(r.budget_micros),notifyBelow:this.dollars(r.notify_below_micros)};},
  key(r){return {raw:r,id:r.id,name:r.name,userId:r.user_id,user:USERS.find(u=>u.id===r.user_id)?.name||r.user_id,prefix:r.prefix,tail:r.tail,models:r.model_patterns.includes('*')?'全部模型':r.model_patterns.join('、'),used:this.dollars(r.used_micros),limit:r.quota_micros==null?null:this.dollars(r.quota_micros),rpm:r.rpm,conc:r.concurrency,exp:r.expires_at?this.time(r.expires_at):'永不过期',last:this.time(r.last_used_at),on:r.enabled&&!r.revoked_at,revoked:!!r.revoked_at,ip:r.allowed_ips.join(', '),created:this.date(r.created_at)};},
  channel(r){
    const c=r.config||{},sc=c.schedule||{};
    return {raw:r,id:r.id,name:r.name,proto:r.protocol,url:r.base_url,enabled:r.enabled,status:r.status,reason:r.last_error||'',cooldownUntil:r.cooldown_until,
      keys:(r.keys||[]).map(k=>({id:k.id,tail:k.tail,enabled:k.enabled,cooldownUntil:k.cooldown_until})),succ:null,ttfb:null,balance:'不支持查询',balanceSupported:false,
      concurrency:c.concurrency??3,load:c.load_factor??1,maxSessions:c.max_sessions??0,windowLimit:this.dollars(c.window_limit_micros),windowUsed:0,mult:(c.cost_rate_ppm??1e6)/1e6,
      avail:[...(c.available_models||[])],cat:c.category||'其他',tags:c.tags||[],proxy:r.proxy_id||'',note:c.note||'',guard:c.guard??null,limitGuard:c.limit_guard??null,autoPruneModels:c.auto_prune_models??null,
      rpmLimit:c.rpm_limit||0,rpmNow:0,concNow:0,dailyLimit:this.dollars(c.daily_limit_micros),dailyUsed:0,ttfbTimeout:c.ttfb_seconds??'',totalTimeout:c.total_seconds??'',clientLock:c.client_lock||null,upstreamClient:c.upstream_client||'',
      sched:{on:sc.enabled||false,from:sc.from||'07:00',to:sc.to||'19:00',days:sc.days||'all',timezone:sc.timezone||'Asia/Shanghai'},created:this.date(r.created_at)};
  },
  model(r){const c=r.config||{},cap={stream:'流式',tools:'工具',vision:'图片输入',image_generation:'生图',reasoning:'推理',cache:'缓存',audio:'音频'};MODEL_LIMIT[r.name]=c.concurrency||100;
    return {raw:r,name:r.name,enabled:r.enabled,available:r.available,fam:this.family(r.name,c.vendor),p:['input','output','cache_read','cache_write'].map(k=>this.dollars(r.prices[k])),share:0,caps:(r.capabilities||[]).map(k=>cap[k]||k),desc:c.description||'',upstreamClient:c.upstream_client||'',routes:(r.routes||[]).map(t=>t.map(x=>({channel_id:x.channel_id,upstream_model:x.upstream_model,weight:x.weight}))),groupId:r.group_id,group:r.group_name||GROUPS.find(g=>g.id===r.group_id)?.name||'default',rate:(r.rate_ppm??1e6)/1e6};},
  log(r,attempts=r.attempts||[]){
    const u=r.usage?.tokens||r.usage||{},s=r.price_snapshot||{},p=s.prices,tin=Number(u.input_tokens||0),tout=Number(u.output_tokens||0),tcache=Number(u.cache_read_tokens||0),tcw=Number(u.cache_write_tokens||0),total=(r.elapsed_ms||0)/1000,ttfb=(r.ttfb_ms||0)/1000;
    const at=attempts.map(a=>({id:a.id,ch:a.channel_id,key:a.key_tail||'',code:a.status_code||0,reason:a.error_code||'',ms:a.elapsed_ms||0,cost:this.dollars(a.cost_micros),created:a.created_at,finished:a.finished_at}));
    return {raw:r,id:r.id,t:this.date(r.created_at),userId:r.user_id,user:USERS.find(x=>x.id===r.user_id)?.name||r.user_name||r.user_id,keyId:r.api_key_id,key:KEYS.find(x=>x.id===r.api_key_id)?.name||r.key_name||(r.api_key_id?'已撤销密钥':'会话调试'),model:r.model,ch:at.at(-1)?.ch||null,attempts:at,
      proto:r.protocol,stream:r.metadata?.stream??r.stream??null,reasoningEffort:extractReasoningEffort(r.metadata),kind:r.status==='succeeded'?((r.attempt_count??at.length)>1?'retried':'ok'):['reserved','streaming'].includes(r.status)?'pending':r.status==='uncertain'&&!r.error_code?'uncertain':'fail',status:r.status,code:r.status==='succeeded'?200:r.metadata?.status_code||at.at(-1)?.code||r.error_code||r.status,
      image:s.billing_mode==='per_image',images:r.usage?.images??0,imageSpec:s.image,
      tin,tout,tcache,tcw,treason:Number(u.reasoning_tokens||0),ttfb,total,tps:tout&&total>ttfb?tout/(total-ttfb):0,cacheHit:tin+tcache+tcw?tcache/(tin+tcache+tcw)*100:0,
      cost:this.dollars(r.billed_micros),up:this.dollars(r.cost_micros),rate:(s.rate_ppm??1e6)/1e6,prices:p?['input','output','cache_read','cache_write'].map(k=>this.dollars(p[k])):null,
      group:GROUPS.find(g=>g.id===s.group_id)?.name||s.group_name||'历史分组',err:r.error_message||r.error_code||'',guard:r.metadata?.guard_hits?.length?r.metadata.guard_hits.map(hit=>hit.name||hit.rule_name||'内容规则').join('、'):['content_blocked','content_rule_blocked'].includes(r.error_code)?'内容规则':null,guardAction:['content_blocked','content_rule_blocked'].includes(r.error_code)?'block':'log',usageSourceCode:r.usage?.source||'',usageSrc:({image_count:'实际返回图片数',upstream:'上游返回',reservation_estimate:'按预留额估算',recovery_reservation_estimate:'进程恢复后按预留额估算',not_sent:'未发送到上游',undelivered:'未送达，未扣费',delivered_estimate:'按已送达内容估算'})[r.usage?.source]||(r.finished_at?'未记录':'尚未结算'),upId:r.metadata?.upstream_request_id||'未记录',inBytes:r.metadata?.input_bytes,outBytes:r.metadata?.output_bytes,
      ip:r.metadata?.ip||'',region:r.metadata?.region||'',geoPending:r.metadata?.region_pending===true,client:r.metadata?.client||'',ua:r.metadata?.user_agent||'',conc:['reserved','streaming'].includes(r.status)?1:0,list:p?(tin*p.input+tout*p.output+tcache*p.cache_read+tcw*p.cache_write)/1e12:null};
  },
  rebuild(){
    this.configureTrends();
    NOW=this.date(new Date().toISOString());ME=API.user.id;
    this.replace(USERS,this.raw.users.map(r=>this.user(r)));if(!USERS.some(u=>u.id===ME))USERS.push(this.user(API.user));
    this.replace(KEYS,this.raw.keys.map(r=>this.key(r)).filter(k=>!k.revoked));
    this.replace(GROUPS,this.raw.groups.map(g=>({id:g.id,name:g.name,rate:g.rate_ppm/1e6,note:g.note,spent:this.dollars(g.spent_30d_micros)})));
    this.replace(PROXIES,this.raw.proxies.map(r=>({raw:r,id:r.id,name:r.name,type:r.config.kind,host:r.config.host,port:r.config.port,user:r.config.username,pass:'',note:r.config.note,on:r.enabled,latency:r.config.last_test?.ok?r.config.last_test.latency_ms:null,test:r.config.last_test})));
    this.replace(CHANNELS,this.raw.channels.map(r=>this.channel(r)));this.replace(MODELS,this.raw.models.map(r=>this.model(r)));this.replace(LOGS,this.raw.logs.map(r=>this.log(r)));
    this.replace(ANNOUNCES,this.raw.announcements.map(r=>({raw:r,id:r.id,title:r.title,body:r.body,level:r.level,pinned:r.pinned,on:r.enabled,at:this.time(r.created_at),toCode:r.audience,to:r.audience==='admin'?'仅管理员':'全部用户',by:USERS.find(u=>u.id===r.author_id)?.name||'管理员'})));
    this.replace(GUARD_RULES,this.raw.rules.filter(r=>r.category==='guard').map(r=>({raw:r,id:r.id,name:r.name,desc:r.config.pattern,preset:!!(r.config.preset||r.config.builtin),kind:(r.config.preset||r.config.builtin)?'预置':'自定义',on:r.enabled,mode:r.config.mode,words:r.config.pattern,scope:r.config.scope||r.config.channels||[],action:r.config.action,hits:r.hits})));
    this.replace(ERR_RULES,this.raw.rules.filter(r=>r.category==='error').map(r=>({raw:r,id:r.id,name:r.name,mode:r.config.mode,kind:({status:'状态码',keyword:'关键词',regex:'正则'})[r.config.mode],match:r.config.pattern,reply:r.config.reply,keepId:r.config.keep_id!==false,on:r.enabled,hide:!!r.config.hide})));
    this.replace(CODES,this.raw.codes.map(r=>({raw:r,id:r.id,code:r.code,amt:this.dollars(r.amount_micros),status:r.revoked_at?'void':r.used_at?'used':r.expires_at&&new Date(r.expires_at)<=new Date()?'expired':'unused',by:USERS.find(u=>u.id===r.used_by)?.name||r.used_by||'',made:this.time(r.created_at),exp:r.expires_at?this.time(r.expires_at):'永不过期'})));
    this.replace(TASKS,this.raw.jobs.map(r=>({raw:r,id:r.name,kind:r.config?.kind||r.name,everySeconds:r.every_seconds,name:r.config?.title||({channel_health:'渠道探活',channel_schedule:'渠道时间表',model_refresh:'刷新上游模型',balance_refresh:'刷新上游余额',daily_stats:'统计汇总',log_cleanup:'日志清理',backup:'数据库备份',notifications:'提醒检查'})[r.config?.kind||r.name]||r.name,every:formatEvery(r.every_seconds),last:this.time(r.last_run?.started_at),result:r.last_run?.result||'尚未执行',ok:r.last_run?r.last_run.status==='succeeded':null,on:r.enabled,next:this.time(r.next_run_at)})));
  },
};
