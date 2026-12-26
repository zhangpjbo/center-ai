'use strict';

const UI = {playGeneration:0,imageUploadGeneration:0,navigation:0,generation:0,errors:[],loadedRole:null,stream:null,preferencesTimer:null,loadPromise:null,catalog:null,logTimer:null,logRefreshSeq:0};
function newUuid(){
  if(typeof crypto.randomUUID==='function')return crypto.randomUUID();
  const bytes=crypto.getRandomValues(new Uint8Array(16));
  bytes[6]=(bytes[6]&15)|64;bytes[8]=(bytes[8]&63)|128;
  const hex=Array.from(bytes,b=>b.toString(16).padStart(2,'0')).join('');
  return `${hex.slice(0,8)}-${hex.slice(8,12)}-${hex.slice(12,16)}-${hex.slice(16,20)}-${hex.slice(20)}`;
}
const val = (form,name) => form.elements.namedItem(name)?.value ?? '';
const num = (value,field,min=0,max=100000) => {
  if(!/^\d+$/.test(String(value)) || !Number.isSafeInteger(+value) || +value<min || +value>max)throw new Error(`${field}须为 ${min}–${max} 的整数`);
  return +value;
};
function micros(value,field='金额',negative=false) {
  const text=String(value).trim(), match=text.match(negative?/^(-?)(\d+)(?:\.(\d{1,6}))?$/:/^()(\d+)(?:\.(\d{1,6}))?$/);
  if(!match)throw new Error(`${field}须为有效数字，最多六位小数`);
  const amount=(BigInt(match[2])*1000000n+BigInt((match[3]||'').padEnd(6,'0')))*(match[1]? -1n:1n);
  if(amount>BigInt(Number.MAX_SAFE_INTEGER)||amount< -BigInt(Number.MAX_SAFE_INTEGER))throw new Error(`${field}超过页面可处理的范围`);
  return Number(amount);
}
const pathId = (resource,id) => `/api/${resource}/${encodeURIComponent(id)}`;
const upstreamId = (protocol,value) => protocol==='gemini'?value.trim().replace(/^models\//,''):value.trim();
const logDetailPath = id => pathId('logs',id)+(S.role==='admin'?'':'?mode=mine');
const ferror = error => typeof I18N !== 'undefined' ? I18N.error(error) : (error instanceof Error ? error.message : '操作失败，请重试');
function saveClientPicker(root,value){
  root.querySelector('[data-client-value]').value=value;
  if(root.dataset.clientPicker==='channel'&&S.draft)S.draft.upstreamClient=value;
  if(root.dataset.clientPicker==='play')S.playClient=value||'auto';
  root.querySelector('[data-client-preview]').textContent=value?'将发送：'+clientUserAgent(value):'沿用实际请求的客户端设置。';
  root.querySelector('[data-client-status]').textContent='';
}
function editClientPicker(t){
  const root=t.closest('[data-client-picker]');if(!root)return false;
  const kind=root.querySelector('[data-client-kind]').value;
  if(t.hasAttribute('data-client-kind')){
    const value=kind==='custom'?'custom:':kind;
    root.querySelector('[data-client-fields]').innerHTML=clientVersionFields(clientParts(value));
    saveClientPicker(root,value);
  }else if(t.hasAttribute('data-client-version')||t.hasAttribute('data-client-ua')){
    saveClientPicker(root,kind==='custom'?'custom:'+t.value:kind+'@'+t.value);
  }
  return true;
}
ACT.latestClientVersion=async button=>{
  const root=button.closest('[data-client-picker]'),id=root.querySelector('[data-client-kind]').value;
  const previous=root.querySelector('[data-client-value]').value,account=API.user?.id;
  const status=root.querySelector('[data-client-status]');button.disabled=true;status.textContent='正在查询最新稳定版本…';
  try{
    const result=await API.post('/api/upstream-clients/'+encodeURIComponent(id)+'/latest',{});
    if(!root.isConnected||account!==API.user?.id||root.querySelector('[data-client-kind]').value!==id||root.querySelector('[data-client-value]').value!==previous)return;
    root.querySelector('[data-client-version]').value=result.version;
    saveClientPicker(root,result.selection);
    status.textContent=`已获取 ${result.version} · ${D.time(result.checked_at)} · 发布源 ${new URL(result.source).hostname}`;
  }catch(error){if(root.isConnected)status.textContent=ferror(error)+'；当前版本未更改。';}
  finally{button.disabled=false;}
};
const pageHtmlOriginal = pageHtml;
pageHtml = p => pageHtmlOriginal({...p,body:(UI.errors.length?`<div class="note" role="alert">${ic('alert')}<span>部分数据读取失败：${h(UI.errors.join('；'))}</span><button class="btn sm" data-act="reload">重试</button></div>`:'')+p.body});

function loginScreen(message='') {
  stopLogAutoRefresh();
  resetPlayContext();
  applyPrefs();
  S.navOpen=false;S.ov=null;S.draft=null;S.draftBaseline=null;S.routeDirty=false;S.routeEdit=null;S.routeEditModel='';$('#overlay').innerHTML='';
  if(document.body)document.body.style.overflow='';
  document.title=(typeof I18N!=='undefined'?I18N.text('登录'):'登录')+' · '+DEFAULT_SITE_NAME;
  S.chSel=[];drawBatch();
  const isEn=prefs.lang==='en',root=$('#app');
  root.innerHTML=`<main class="login-wrap"><section class="card login-card"><div class="card-b"><div style="display:flex;align-items:center;justify-content:space-between;gap:8px"><div class="brand"><div class="brand-mark">${ic('relay',20)}</div><div><b>${h(DEFAULT_SITE_NAME)}</b><span>登录中转站</span></div></div><button type="button" class="btn ghost sm" data-act="toggleLang" data-no-i18n="1" aria-label="切换语言">${isEn?'中文':'EN'}</button></div><h1>欢迎回来</h1><p class="sub">使用你的账户管理密钥、调用模型和查看用量。</p><form data-form="loginDo" class="stack">${field('邮箱','<input class="inp" name="email" type="email" autocomplete="username" required autofocus>')}${field('密码','<input class="inp" name="password" type="password" autocomplete="current-password" required>')}<div id="login-error" class="err" role="alert">${h(message)}</div><button class="btn primary" type="submit">登录</button></form><div class="hint">首次管理员由部署配置初始化。需要账户时请联系站点管理员。</div><button class="btn ghost sm" data-act="registerView">注册账户</button></div></section></main>`;
  if(typeof I18N!=='undefined')I18N.apply(root);
  $('#app input')?.focus();
}
function registrationScreen(){
  applyPrefs();
  const isEn=prefs.lang==='en',root=$('#app');
  root.innerHTML=`<main class="login-wrap"><section class="card login-card"><div class="card-b"><div style="display:flex;align-items:center;justify-content:space-between;gap:8px"><h1>注册账户</h1><button type="button" class="btn ghost sm" data-act="toggleLang" data-no-i18n="1" aria-label="切换语言">${isEn?'中文':'EN'}</button></div><p class="sub">站点开放注册时可创建账户。</p><form data-form="registerDo" class="stack">${field('名称','<input class="inp" name="name" maxlength="100" required>')}${field('邮箱','<input class="inp" name="email" type="email" autocomplete="username" required>')}${field('密码','<input class="inp" name="password" type="password" minlength="12" maxlength="256" autocomplete="new-password" required>')}<div id="login-error" class="err" role="alert"></div><button class="btn primary">注册</button></form><button class="btn ghost" data-act="loginView">返回登录</button></div></section></main>`;
  if(typeof I18N!=='undefined')I18N.apply(root);
}
function hydrateSettings(){
  const site=D.settings.site||{},routing=D.settings.routing||{},guard=D.settings.guard||{},limits=D.settings.limits||{},errors=D.settings.errors||{};
  S.siteName=site.name||DEFAULT_SITE_NAME;S.cfg={...S.cfg,baseUrl:(site.public_base_url||location.origin).replace(/\/$/,''),openaiPath:'/v1',ttfb:routing.ttfb_seconds??15,total:routing.total_seconds??600};
  Object.assign(S.sw,{register:site.registration??false,body:site.log_bodies??false,logIp:site.log_ip??true,geo:site.geo??true,userLook:site.user_appearance??true,walletMail:!!D.preferences.wallet_mail,fallback:routing.fallback??false,alertDown:site.alert_down??true,alertBalance:site.alert_balance??true});
  Object.assign(S.sched,{sticky:routing.sticky??true,stickyMin:routing.sticky_minutes??30,noSession:routing.no_session||'user-model',cacheSwap:routing.cache_swap||'key-first',pick:routing.pick||'weight',failN:routing.failure_threshold??2});
  Object.assign(GUARD,{on:guard.enabled??true,action:guard.action||'log',level:guard.level||'standard',notify:guard.notify??false,banAfter:guard.ban_after??0,message:guard.message||'请求内容触发了安全策略',whitelist:[...(guard.whitelist||[])]});
  Object.assign(LIMITG,{on:limits.enabled??true,reserve:limits.reserve_percent??90,onHit:limits.on_hit||'pause',cooldown:(limits.cooldown_seconds??600)/60,items:{window:limits.window??true,rpm:limits.rpm??true,conc:limits.concurrency??true,daily:limits.daily??true}});
  Object.assign(ERRMSG,{on:errors.enabled??true,hideUrl:errors.hide_url??true,keepRaw:errors.keep_raw??false,suffix:errors.suffix??'（请求 ID：{request_id}）'});
  Object.assign(PAY,{alipay:false,wechat:false,stripe:false},site.payments||{});
  S.bg={...BG_DEFAULT(),...(D.settings.appearance||{}),custom:[...D.assets.map(a=>({id:a.id,name:a.name||'背景图片',url:a.url,owner:a.owner_id,shared:a.shared})),...(D.settings.appearance?.custom||[]),...(D.preferences.external_backgrounds||[])].filter(a=>safeBackgroundUrl(a.url))};
  S.bgU={...BGU_DEFAULT(),...(D.preferences.background||{})};
  if(D.preferences.style)Object.assign(prefs,D.preferences.style);applyPrefs();
  S.hideBanner=!!D.preferences.hide_banner;
}
function aggregateActualData(){
  const daily=new Map();
  for(let i=179;i>=0;i--){const date=new Date(NOW);date.setDate(date.getDate()-i);date.setHours(0,0,0,0);daily.set(ymd(date),{date,label:mmdd(date),dow:date.getDay(),...D.emptyTrends(),total:0,req:0,ok:0,tin:0,tout:0,tcache:0,tcw:0,treason:0,tok:0,ttfbSum:0,ttfbN:0,tpsSum:0,tpsN:0,hours:Array.from({length:24},()=>({req:0,cost:0}))});}
  for(const l of LOGS){const d=daily.get(ymd(l.t));if(!d)continue;d.req++;d.total+=l.cost;d[D.family(l.model)]+=l.cost;d.ok+=l.status==='succeeded'?1:0;for(const key of ['tin','tout','tcache','tcw','treason'])d[key]+=l[key];d.hours[l.t.getHours()].req++;d.hours[l.t.getHours()].cost+=l.cost;if(l.ttfb){d.ttfbSum+=l.ttfb;d.ttfbN++;}if(l.tps){d.tpsSum+=l.tps;d.tpsN++;}}
  D.replace(DAYS,[...daily.values()].map(d=>({...d,tok:d.tin+d.tout+d.tcache+d.tcw,succ:d.req?d.ok/d.req*100:0,ttfb:d.ttfbN?d.ttfbSum/d.ttfbN:0,tps:d.tpsN?d.tpsSum/d.tpsN:0,hour:d.hours.map(h=>d.req?h.req/d.req:0)})));
  D.replace(HOURLY,DAYS.flatMap((d,day)=>d.hours.map((h,hour)=>({day,hour,...h}))));
  const total=LOGS.reduce((n,l)=>n+l.cost,0);
  for(const m of MODELS)m.share=total?LOGS.filter(l=>l.model===m.name).reduce((n,l)=>n+l.cost,0)/total:0;
  for(const u of USERS){const mine=LOGS.filter(l=>l.userId===u.id);u.month=mine.filter(l=>l.t.getMonth()===NOW.getMonth()&&l.t.getFullYear()===NOW.getFullYear()).reduce((n,l)=>n+l.cost,0);u.last=mine[0]?`${mmdd(mine[0].t)} ${hms(mine[0].t)}`:'从未';}
  const now=Date.now();
  D.replace(REALTIME,Array.from({length:60},(_,i)=>{const end=now-(59-i)*60000;return {t:new Date(end),qps:LOGS.filter(l=>+new Date(l.raw.created_at)>end-60000&&+new Date(l.raw.created_at)<=end).length/60,conc:LOGS.filter(l=>+new Date(l.raw.created_at)<=end&&(!l.raw.finished_at||+new Date(l.raw.finished_at)>end)).length};}));
  for(const id of Object.keys(HEALTH))delete HEALTH[id];
  // Model health comes from site-wide server totals, independently of the log list.
  for(const c of CHANNELS){const at=LOGS.flatMap(l=>l.attempts.filter(a=>a.ch===c.id).map(a=>({a,l})));c.rpmNow=at.filter(x=>+new Date(x.a.created)>now-60000).length;c.concNow=at.filter(x=>!x.a.finished).length;c.windowUsed=at.filter(x=>+new Date(x.a.created)>now-5*3600000).reduce((n,x)=>n+x.a.cost,0);c.dailyUsed=at.filter(x=>ymd(x.l.t)===ymd(NOW)).reduce((n,x)=>n+x.a.cost,0);c.succ=at.length?at.filter(x=>x.a.code>=200&&x.a.code<300).length/at.length*100:null;
    HEALTH[c.id]=Array.from({length:24},(_,i)=>{const end=now-(23-i)*3600000,rows=at.filter(x=>+new Date(x.a.created)>end-3600000&&+new Date(x.a.created)<=end),ok=rows.filter(x=>x.a.code>=200&&x.a.code<300);return {from:end-3600000,req:rows.length,ok:ok.length,probes:0,probeOk:0,ttfb:ok.length?ok.reduce((n,x)=>n+x.l.ttfb,0)/ok.length:null};});}
}
async function loadData(){
  const generation=++UI.generation,role=S.role,admin=API.user.role==='admin'&&role==='admin',scope=admin?{}:{user_id:API.user.id};
  const previousUser=API.user.id;UI.errors=[];
  const jobs={
    settings:()=>API.get('/api/settings'),notifications:()=>API.get('/api/notifications?limit=20'),errorHistory:()=>admin?API.all('/api/errors/history'):Promise.resolve([]),limitEvents:()=>admin?API.all('/api/limits/events'):Promise.resolve([]),preferences:()=>API.get('/api/preferences').then(r=>r.item),assets:()=>API.get('/api/assets').then(r=>r.items),
    users:()=>admin?API.all('/api/users'):Promise.resolve([API.user]),keys:()=>API.all('/api/keys',scope),models:()=>API.all('/api/models',admin?{}:{public_only:true}),
    logs:()=>API.all('/api/logs',{mode:admin?'default':'mine',from:displayDateIso(new Date(Math.min(+drRange('logs').from,+NOW-86400000))),to:new Date().toISOString()}),announcements:()=>API.get('/api/announcements').then(r=>r.items),
    wallet:()=>API.get(`/api/wallet?limit=100&user_id=${API.user.id}`),ledger:()=>API.all('/api/wallet',{user_id:API.user.id}),
    catalog:()=>admin?(UI.catalog||(UI.catalog=API.get('/api/price-catalog').catch(error=>{UI.catalog=null;throw error;}))):Promise.resolve(null),
    channels:()=>admin?API.all('/api/channels'):Promise.resolve([]),groups:()=>admin?API.all('/api/groups'):Promise.resolve([]),proxies:()=>admin?API.all('/api/proxies'):Promise.resolve([]),
    codes:()=>admin?API.all('/api/codes'):Promise.resolve([]),rules:()=>admin?API.get('/api/rules').then(r=>r.items):Promise.resolve([]),jobs:()=>admin?API.get('/api/jobs').then(r=>r.items):Promise.resolve([]),
  };
  const entries=Object.entries(jobs);const results=await Promise.allSettled(entries.map(([,job])=>job()));
  if(generation!==UI.generation||API.user?.id!==previousUser)return false;
  results.forEach((result,i)=>{const key=entries[i][0];if(result.status==='fulfilled'){if(key in D.raw)D.raw[key]=result.value;else D[key]=result.value;}else{UI.errors.push(`${key}: ${ferror(result.reason)}`);if(key in D.raw)D.raw[key]=[];else D[key]=['assets','errorHistory','limitEvents','ledger'].includes(key)?[]:key==='wallet'?null:key==='notifications'?{items:[],unread:0,total:0}:{};}});
  if(D.wallet?.wallet){const w=D.wallet.wallet;API.user={...API.user,...w};const self=D.raw.users.find(u=>u.id===API.user.id);if(self)Object.assign(self,w);}
  D.rebuild();aggregateActualData();if(!await loadStatistics(generation,previousUser))return false;hydrateSettings();
  D.replace(LIMIT_EVENTS,(D.limitEvents||[]).filter(e=>Date.now()-new Date(e.created_at)<2*86400000).map(e=>({t:D.time(e.created_at),ch:chName(e.channel_id),what:e.kind,act:e.detail,dur:'见事件时间'})));
  D.replace(LEDGER,(D.ledger||[]).map(r=>({id:r.id,t:D.time(r.created_at),kindGroup:r.kind==='usage'?'usage':['redeem','payment'].includes(r.kind)?'recharge':'adjustment',type:r.kind==='usage'?'消费':['redeem','payment'].includes(r.kind)?'充值':'调整',amt:D.dollars(r.amount_micros),bal:D.dollars(r.balance_after_micros),note:r.note})));
  D.replace(WALLET,LEDGER.filter(r=>r.amt>0));D.replace(ORDERS,(D.wallet?.orders||[]).map(r=>({id:r.id,t:D.time(r.created_at),by:r.provider,amt:D.dollars(r.amount_micros),status:r.status})));
  if(!MODELS.some(m=>m.name===S.model))S.model=MODELS[0]?.name||'';
  if(!MODELS.some(m=>m.name===S.playModel&&Boolean(m.raw.config?.image_generation)===(S.playMode==='image')))S.playModel=MODELS.find(m=>m.enabled&&Boolean(m.raw.config?.image_generation)===(S.playMode==='image'))?.name||'';
  if(!KEYS.some(k=>k.id===S.cfgKey))S.cfgKey=KEYS.find(k=>k.userId===ME)?.id||'';
  if(!USERS.some(u=>u.id===S.playUser))S.playUser=ME;
  S.logUpdatedAt=Date.now();
  UI.loadedRole=role;return true;
}
function stopLogAutoRefresh(){
  if(UI.logTimer){clearInterval(UI.logTimer);UI.logTimer=null;}
}
function syncLogAutoRefresh(){
  stopLogAutoRefresh();
  if(!API.user||S.page!=='logs'||(!S.logAutoRefresh&&!LOGS.some(l=>l.geoPending)))return;
  UI.logTimer=setInterval(()=>{
    if(!API.user||S.page!=='logs'||(!S.logAutoRefresh&&!LOGS.some(l=>l.geoPending))){stopLogAutoRefresh();return;}
    if(document.hidden||S.logRefreshing||S.ov||SP)return;
    refreshLogsOnly({silent:true}).catch(()=>{});
  },5000);
}
async function refreshLogsOnly({silent=false}={}){
  if(!API.user)return false;
  const seq=++UI.logRefreshSeq,generation=UI.generation,role=S.role,admin=API.user.role==='admin'&&role==='admin',userId=API.user.id;
  if(!silent){S.logRefreshing=true;if(S.page==='logs')render();}
  try{
    const range=drRange('logs');
    const items=await API.all('/api/logs',{mode:admin?'default':'mine',from:displayDateIso(new Date(Math.min(+range.from,+NOW-86400000))),to:new Date().toISOString()});
    if(seq!==UI.logRefreshSeq||generation!==UI.generation||API.user?.id!==userId||S.role!==role)return false;
    NOW=D.date(new Date().toISOString());
    D.raw.logs=items;
    D.replace(LOGS,items.map(r=>D.log(r)));
    aggregateActualData();
    S.logUpdatedAt=Date.now();
    if(S.page==='logs'){
      if(silent&&$('#tbl')){
        const tbl=$('#tbl');
        tbl.innerHTML=logsTable();
        if(typeof I18N!=='undefined')I18N.apply(tbl);
        const meta=$('#log-sync-meta');
        if(meta){
          const txt=`${S.logAutoRefresh?'每 5 秒自动刷新 · ':''}更新于 ${hms(new Date(S.logUpdatedAt))}`;
          meta.textContent=typeof I18N!=='undefined'?I18N.text(txt):txt;
        }
      }else{
        render();
      }
      syncLogAutoRefresh();
    }
    return true;
  }finally{
    if(seq===UI.logRefreshSeq&&S.logRefreshing){S.logRefreshing=false;if(S.page==='logs')render();}
  }
}
async function redrawData(){
  await API.identify();
  if(!await loadData())return;
  const draft=S.draft;
  if(S.ov?.type==='channel'&&draft?.id){
    const keys=chan(draft.id)?.keys||[];
    for(const key of draft.keys){
      const saved=keys.find(k=>k.id===key.id);
      if(saved){Object.assign(key,saved);syncBaselineKeyEnabled(key.id,!!saved.enabled);}
    }
  }
  render();renderOverlay();
}
async function mutation(message,operation,{close=true,reload=true}={}){
  const result=await operation();if(close)closeOv();if(reload)await redrawData();if(message)toast(message);return result;
}
function confirmAction(title,text,fn,{yes='确认',returnTo=null}={}){S.ov={type:'confirm',title,text,yes,fn,returnTo};renderOverlay(true);}
function settlementPanel(log,admin){
  const row=log.raw,review=row.review,actor=USERS.find(user=>user.id===review?.actor_id);
  const amount=micros=>micros==null?'未记录':cost4(D.dollars(micros));
  return `<div class="sec"><div class="sec-t">结算核查</div><dl class="dl"><dt>核查原因</dt><dd>${h(reviewReason(row.review_reason))}</dd><dt>用量依据</dt><dd>${h(log.usageSrc)}</dd><dt>实际扣费</dt><dd>${amount(row.billed_micros)}</dd>${admin?`<dt>原预留 / 未扣差额</dt><dd>${amount(row.reserved_micros)} / ${amount(row.metadata?.unbilled_micros)}</dd>`:''}<dt>核查状态</dt><dd>${row.reviewed_at?'已核查，保留原入账金额 · '+h(D.time(row.reviewed_at)):'待管理员核查'}</dd>${admin&&review?`<dt>核查人</dt><dd>${h(actor?.name||review.actor_id)}</dd><dt>核查依据</dt><dd>${h(review.note)}</dd><dt>账本记录</dt><dd>${h(review.evidence?.ledger_id??'未记录')}</dd>`:''}</dl>
    ${admin&&!row.reviewed_at?`<form class="stack" data-form="confirmReview"><label class="field">核查依据<textarea class="inp" name="note" rows="2" maxlength="1000" required placeholder="填写已比对的账单或用量依据；不要填写密钥或提示词"></textarea></label><div><button class="btn primary">确认原入账金额</button></div></form>`:''}
    ${admin?'<button type="button" class="btn ghost sm" data-act="reviewQueue">结算核查队列</button>':''}</div>`;
}

ACT.reviewQueue=async el=>{
  const status=el.dataset.status||'pending',page=Number(el.dataset.page||1),navigation=UI.navigation,account=API.user?.id,previous=S.ov;
  const result=await API.get('/api/settlement-reviews?'+new URLSearchParams({status,page,limit:20}));
  if(navigation!==UI.navigation||API.user?.id!==account||S.role!=='admin'||previous!==S.ov)return;
  S.ov={type:'reviewQueue',status,page,...result};renderOverlay(true);
};
OV.reviewQueue=queue=>{
  const tab=(value,label)=>`<button class="btn sm" data-act="reviewQueue" data-status="${value}" aria-pressed="${queue.status===value}" ${queue.status===value?'disabled':''}>${label}</button>`;
  const step=(page,label,disabled)=>`<button class="btn sm" data-act="reviewQueue" data-page="${page}" data-status="${h(queue.status)}" ${disabled?'disabled':''}>${label}</button>`;
  return {kind:'modal wide',title:'结算核查队列',body:`<div class="ov-b pad stack"><div class="bar">${tab('pending','待核查')}${tab('confirmed','已核查')}<span class="sp"></span><span class="mut small">全部日期 · ${queue.total} 条</span></div>${queue.items.length?`<div class="tbl-wrap"><table class="tbl"><thead><tr><th>请求 / 模型</th><th>响应方式</th><th>核查原因</th><th>已入账</th></tr></thead><tbody>${queue.items.map(row=>`<tr class="click" tabindex="0" data-act="openOv" data-t="log" data-id="${h(row.request_id)}"><td class="cell2"><b>${h(row.model)}</b><small>${h(D.time(row.created_at))} · ${h(row.request_id)}</small></td><td>${streamLabel(row.stream)}</td><td>${h(reviewReason(row.review_reason))}</td><td>${cost4(D.dollars(row.billed_micros))}</td></tr>`).join('')}</tbody></table></div>`:'<div class="empty">没有符合条件的结算记录</div>'}</div>`,foot:step(queue.page-1,'上一页',queue.page<=1)+step(queue.page+1,'下一页',queue.page*20>=queue.total)};
};
FORM.confirmReview=async form=>{
  const id=S.ov.id,navigation=UI.navigation,account=API.user?.id;
  const note=val(form,'note').trim();
  if(!note||new TextEncoder().encode(note).length>1000)throw new Error('核查依据须为 1–1000 字节');
  await API.post(pathId('settlement-reviews',id),{action:'confirm_estimate',note});
  if(navigation!==UI.navigation||account!==API.user?.id||S.ov?.id!==id)return;
  await openResourceOverlay('log',id);render();toast('核查已记录，未变更扣费');
};
ACT.modelListed=async el=>{
  const model=MODELS.find(item=>item.name===el.dataset.id),listed=model.raw.config?.listed===false;
  await mutation(listed?'模型已在目录展示':'模型已从目录隐藏',()=>API.patch(pathId('models',model.name),{config:{listed}}),{close:false});
};
FORM.mergeModelRoutes=form=>{
  const target=form.dataset.target,source=val(form,'source');
  confirmAction('合并重复模型线路',`将「${source}」缺少的线路加入「${target}」同层分流。新目录仅展示「${target}」，沿用它的定价和能力；原模型名仍按原路由、价格和 Key 权限直调。`,async()=>{
    await mutation('线路已合并，原模型名保留直调',async()=>{
      const result=await API.post(pathId('models',target)+'/merge-routes',{source_name:source});
      S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;return result;
    });
  });
};
async function savePreference(change){D.preferences={...D.preferences,...change};await API.post('/api/preferences',D.preferences);}
async function saveSetting(key,change){const value={...(D.settings[key]||{}),...change};await API.post(`/api/settings/${key}`,value);D.settings[key]=value;hydrateSettings();}

window.relayAction=async(el,event)=>{
  const action=ACT[el.dataset.act];if(!action)return toast('该操作尚未接入，请刷新页面后重试','critical');
  const disable=el.tagName==='BUTTON';if(disable)el.disabled=true;
  try{await action(el,event);}catch(error){toast(ferror(error),'critical');}finally{if(disable&&el.isConnected)el.disabled=false;}
};
window.relaySubmit=async form=>{
  const action=FORM[form.dataset.form];if(!action)return;
  const buttons=[...form.querySelectorAll('button'),...document.querySelectorAll(`button[form="${form.id}"]`)];buttons.forEach(b=>b.disabled=true);
  try{await action(form);}catch(error){const area=$('#login-error');if(area)area.textContent=ferror(error);else toast(ferror(error),'critical');}finally{buttons.forEach(b=>b.disabled=false);}
};
window.relayNavigate=async()=>{
  if(!API.user)return loginScreen();
  const match=location.hash.match(/^#\/(admin|user)\/([\w-]+)(?:\?(.*))?$/);
  const role=API.user.role==='admin'?(match?.[1]||'admin'):'user',pages=NAV[role].flatMap(x=>x[1].map(p=>p[0]));
  const nextPage=match&&pages.includes(match[2])?match[2]:pages[0];
  if(S.role==='admin'&&S.page==='models'&&S.routeDirty&&(role!=='admin'||nextPage!=='models')){
    const targetHash=match?location.hash:`#/${role}/${nextPage}`;
    history.replaceState(null,'','#/admin/models');
    confirmAction(
      '放弃未保存的路由修改？',
      `当前模型「${S.model}」的路由修改尚未保存。离开此页将丢弃这些改动。`,
      async()=>{
        S.routeDirty=false;S.routeEdit=null;S.routeEditModel='';
        closeOv();
        history.replaceState(null,'',targetHash);
        if(location.hash!==targetHash)location.hash=targetHash;
        else await window.relayNavigate();
      },
      {yes:'放弃并离开'}
    );
    return;
  }
  const navigation=++UI.navigation;
  S.role=role;S.page=nextPage;S.styleOpen=false;S.navOpen=false;S.drOpen=null;S.ov=null;S.draft=null;S.draftBaseline=null;S.limitOrder=null;
  $('#overlay').innerHTML='';
  if(document.body)document.body.style.overflow='';
  const roleLoaded=UI.loadedRole===role;
  if(!roleLoaded){
    UI.loadedRole=null;D.raw.logs=[];LOGS.length=0;S.logCh='all';S.logModel='all';S.logQuery='';S.logFilter='all';S.logStream='all';pgState('logs').p=1;
    $('#app').innerHTML='<main class="login-wrap"><div class="card card-b"><span class="spin"></span> 正在读取账户数据…</div></main>';if(!await loadData())return;
  }else if(S.page==='models'){
    await refreshModelHealth();
  }
  if(!API.user||navigation!==UI.navigation)return;
  render();syncLogAutoRefresh();window.scrollTo(0,0);
  if(roleLoaded&&S.page==='logs'){
    refreshLogsOnly({silent:true}).catch(()=>{});
  }
};
window.relayRefreshLogs=()=>{
  if(API.user&&S.page==='logs'&&!S.logRefreshing)refreshLogsOnly({silent:true}).catch(()=>{});
};
Object.assign(FORM,{
  async loginDo(form){await API.login(val(form,'email').trim(),val(form,'password'));form.reset();UI.loadedRole=null;history.replaceState(null,'',`#/${API.user.role}/${API.user.role==='admin'?'overview':'usage'}`);await window.relayNavigate();},
  async registerDo(form){await API.post('/api/auth/register',{name:val(form,'name').trim(),email:val(form,'email').trim(),password:val(form,'password')});loginScreen('账户创建成功，请登录。');},
});
Object.assign(ACT,{
  loginView:()=>loginScreen(),registerView:()=>registrationScreen(),
  async logout(){stopLogAutoRefresh();await API.post('/api/auth/logout');UI.stream?.abort();UI.catalog=null;D.catalog=null;API.user=null;API.csrf=null;++UI.generation;UI.loadedRole=null;for(const key of Object.keys(D.raw))D.raw[key]=[];for(const rows of [KEYS,USERS,CHANNELS,MODELS,LOGS,CODES,LEDGER])rows.length=0;loginScreen();},
  reload:()=>redrawData(),copy:el=>copyText(el.dataset.copy),closeOv:dismissOv,
  async pref(el){prefs[el.dataset.k]=el.dataset.v;applyPrefs();await savePreference({style:{...prefs}});render();if(S.ov)renderOverlay();},
  async toggleLang(){
    prefs.lang=prefs.lang==='en'?'zh-CN':'en';
    applyPrefs();
    if(API.user){
      render();if(S.ov)renderOverlay();
      await savePreference({style:{...prefs}}).catch(()=>{});
    }else if($('#app form[data-form="registerDo"]')){
      registrationScreen();
    }else{
      loginScreen();
    }
  },
  style(){S.styleOpen=!S.styleOpen;render();},
  toggleNav(){
    S.navOpen=!S.navOpen;
    if(S.navOpen){S.styleOpen=false;S.drOpen=null;spClose();}
    syncNavDrawer();
  },
  closeNav(){
    if(!S.navOpen)return;
    S.navOpen=false;
    syncNavDrawer();
  },
  set(el){S[el.dataset.k]=el.dataset.v;pgFirst();render();},
  async refreshLogs(){
    if(await refreshLogsOnly({silent:false}))toast('调用日志已刷新');
  },
  logBodyMode(el){
    S.logBodyView=el.dataset.v==='json'?'json':'chat';
    renderOverlay();
  },
  copyLogBody(el){
    const L=LOGS.find(l=>l.id===el.dataset.id);
    const val=L?.raw?.metadata?.[el.dataset.k];
    if(val!==undefined)copyText(JSON.stringify(val,null,2));
  },
  async toggleLogAuto(){
    S.logAutoRefresh=!S.logAutoRefresh;
    syncLogAutoRefresh();
    render();
    if(S.logAutoRefresh){
      toast('已开启自动刷新（每 5 秒）');
      await refreshLogsOnly({silent:true}).catch(()=>{});
    }else{
      toast('已关闭自动刷新');
    }
  },
  pickModel(el){
    const next=el.dataset.id;
    if(next===S.model)return;
    const go=()=>{S.model=next;S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;closeOv();render();};
    if(S.routeDirty){
      confirmAction('放弃未保存的路由修改？',`当前模型「${S.model}」的路由修改尚未保存。切换到「${next}」将丢弃这些改动。`,go,{yes:'放弃并切换'});
      return;
    }
    S.model=next;S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;render();
  },
  setModelFilter(el){S.modelListFilter=el.dataset.v||'all';render();},
  testModel(el){
    const m=MODELS.find(x=>x.name===el.dataset.id);
    if(!m)return;
    resetPlayContext();
    clearPlayImageInputs();
    S.playMode=m.raw.config?.image_generation?'image':'text';
    S.playModel=m.name;
    S.playCh='auto';
    S.playImageOperation='generate';
    S.playImageAPI='images';
    location.hash='#/admin/play';
  },
  modelDel(el){
    const name=el.dataset.id,m=MODELS.find(x=>x.name===name);
    if(!m)return;
    const hopCount=(m.routes||[]).flat().length;
    confirmAction(
      '删除公开模型',
      `确定删除公开模型「${m.name}」及其 ${hopCount} 条路由配置？删除后无法再通过该模型名发起新请求；历史调用日志保留，已有密钥的模型白名单规则不会自动修改。`,
      ()=>mutation('模型已删除',async()=>{
        await API.delete(pathId('models',name));
        S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;
        if(S.model===name)S.model='';
      }),
      {yes:'删除'}
    );
  },
  pickUmodel(el){S.umodel=el.dataset.id;render();},
  pgGo(el){pgState(el.dataset.k).p=Number(el.dataset.p);render();},more(){S.logLimit+=30;render();},
  drOpen(el){S.drOpen=S.drOpen===el.dataset.k?null:el.dataset.k;render();},
  async drPick(el){const key=el.dataset.k,value=el.dataset.v;if(value==='custom'){const from=$(`[data-dr="from"][data-k="${key}"]`)?.value,to=$(`[data-dr="to"][data-k="${key}"]`)?.value;if(!from||!to||from>to)throw new Error('请选择有效的起止日期');S.drCustom[key]={from,to};}S.dr[key]=value;S.drOpen=null;pgFirst();await redrawData();},
  drill(el){S.logQuery=el.dataset.q||'';S.dr.logs=S.dr.trend;S.drCustom.logs=S.drCustom.trend;location.hash=`#/${S.role}/logs`;},
  clearLogQuery(){S.logQuery='';pgFirst();render();},
  async confirmDo(){
    const ov=S.ov,fn=ov?.fn;
    if(!fn||ov.busy)return;
    ov.busy=true;renderOverlay();
    try{await fn();}
    finally{ov.busy=false;if(S.ov===ov)renderOverlay();}
  },
  async openOv(el){await openResourceOverlay(el.dataset.t,el.dataset.id);},
});

window.addEventListener('relay-session-expired',()=>{stopLogAutoRefresh();++UI.generation;UI.loadedRole=null;UI.stream?.abort();loginScreen('登录已过期，请重新登录。');});
window.addEventListener('beforeunload',e=>{if(S.page==='models'&&S.routeDirty){e.preventDefault();e.returnValue='';}});

const modalFoot = (label='保存') => `<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">${label}</button>`;
function topupDollars(amount){
  const value=BigInt(amount),fraction=(value%1000000n).toString().padStart(6,'0').replace(/0+$/,'').padEnd(2,'0');
  return `$${(value/1000000n).toLocaleString('en-US')}.${fraction}`;
}
ACT.openBulkTopup=()=>{
  const storageKey=`centerai:pending-topup:${API.user.id}`;
  let request;
  try{request=JSON.parse(sessionStorage.getItem(storageKey));}catch{throw new Error('无法读取上次充值批次，请检查本站会话存储后重试。');}
  S.ov={type:'bulkTopup',storageKey,request,submitted:!!request};renderOverlay(true);
};
OV.bulkTopup=draft=>{
  const request=draft.request,scope='全站所有账号，含管理员和已禁用账号，不受搜索或分页影响。';
  if(!request)return {kind:'modal',title:'全员充值',body:`<form class="ov-b pad" data-form="previewBulkTopup" id="ovf">
    <div class="note">${ic('users')}<span>${scope}</span></div>
    ${field('每人充值金额（美元）',`<input class="inp mono" name="amt" inputmode="decimal" value="${h(draft.amountText)}" placeholder="例如：10.00" required autofocus>`,'金额须大于 0，最多六位小数。')}
    ${field('备注',`<input class="inp" name="note" value="${h(draft.note)}" placeholder="例如：十二月活动赠金" maxlength="1000" required>`,'会出现在每个账号的账单明细中。')}</form>`,foot:modalFoot('核对充值')};
  return {kind:'modal',title:'确认全员充值',body:`<div class="ov-b pad"><p class="sub">${scope}</p>
    <dl class="dl"><dt>到账人数</dt><dd>${h(request.expected_count)} 人</dd><dt>每人金额</dt><dd class="mono">${topupDollars(request.amount_micros)}</dd>
    <dt>充值总额</dt><dd class="mono"><b>${topupDollars(BigInt(request.amount_micros)*BigInt(request.expected_count))}</b></dd><dt>备注</dt><dd>${h(request.note)}</dd></dl>
    ${draft.submitted&&!draft.busy?`<div class="note">${ic('info')}<span>上次提交的结果尚未确认。重试沿用原批次，不会重复入账。</span></div>`:''}</div>`,
    foot:`<button class="btn" data-act="${draft.submitted?'closeOv':'editBulkTopup'}">${draft.submitted?'关闭':'返回修改'}</button><button class="btn primary" data-act="submitBulkTopup" ${draft.busy?'disabled':''}>${draft.busy?'正在入账…':draft.submitted?'重试原批次':'确认充值'}</button>`};
};
FORM.previewBulkTopup=async form=>{
  const draft=S.ov,amountText=val(form,'amt').trim(),amount=micros(amountText,'每人充值金额'),note=val(form,'note').trim();
  if(!amount)throw new Error('每人充值金额必须大于 0');
  if(!note||note.includes('\0')||new TextEncoder().encode(note).length>1000)throw new Error('备注须为 1–1000 字节，不能包含空字符');
  const {total}=await API.get('/api/users?limit=10');
  if(S.ov!==draft||draft.request)return;
  if(!Number.isSafeInteger(total)||total<1)throw new Error('无法确认到账人数，请重新核对');
  Object.assign(draft,{amountText,note,request:{operation_id:newUuid(),expected_count:total,amount_micros:amount,note}});
  renderOverlay(true);
};
ACT.editBulkTopup=()=>{S.ov.request=null;renderOverlay(true);};
ACT.submitBulkTopup=async()=>{
  const draft=S.ov,request=draft.request;
  if(!request||draft.busy)return;
  const saved=JSON.stringify(request),forget=()=>{if(sessionStorage.getItem(draft.storageKey)===saved)sessionStorage.removeItem(draft.storageKey);};
  try{sessionStorage.setItem(draft.storageKey,saved);}catch{throw new Error('无法保存充值批次。请允许本站使用会话存储后重试，本次未提交。');}
  draft.busy=true;draft.submitted=true;renderOverlay();
  let result;
  try{result=await API.post('/api/wallet/topup-all',request);}catch(error){
    if([400,404,409].includes(error.status)){forget();draft.request=null;draft.submitted=false;draft.note=request.note;}
    draft.busy=false;if(S.ov===draft)renderOverlay(true);
    if(error.status===404)throw new Error('当前服务尚未启用全员充值，本次未入账。');
    throw error;
  }
  forget();if(S.ov===draft)closeOv();
  toast(`已为 ${result.recipient_count} 个账号充值，每人 ${topupDollars(request.amount_micros)}`);
  await redrawData();
};
OV.user=o=>{const u=USERS.find(u=>u.id===o.id)?.raw||{name:'',email:'',role:'user',enabled:true,concurrency:D.settings.site?.default_concurrency??6};return {kind:'modal',title:o.id==='new'?'添加用户':'编辑用户',body:`<form class="ov-b pad stack" data-form="userDo" id="ovf">${field('名称',`<input class="inp" name="name" value="${h(u.name)}" required maxlength="100" autofocus>`)}${field('邮箱',`<input class="inp" name="email" value="${h(u.email)}" type="email" required>`)}${field(o.id==='new'?'初始密码':'新密码（留空保持）',`<input class="inp" name="password" type="password" minlength="12" autocomplete="new-password" ${o.id==='new'?'required':''}>`,'至少 12 个字符。修改密码会使旧会话失效。')}<div class="fgrid">${field('角色',`<select class="sel" name="role"><option value="user" ${u.role==='user'?'selected':''}>用户</option><option value="admin" ${u.role==='admin'?'selected':''}>管理员</option></select>`)}${field('并发上限',`<input class="inp" name="concurrency" type="number" min="1" max="1000" value="${u.concurrency}">`)}</div></form>`,foot:modalFoot(o.id==='new'?'创建用户':'保存')};};
function keyModelOptions(selected=[]){
  return [...new Set([...(selected||[]).filter(x=>x&&x!=='*'),...MODELS.filter(m=>m.enabled!==false).map(m=>m.name)])];
}
function keyModelPickerHtml(selected){
  const picked=(selected||[]).filter(x=>x&&x!=='*'), list=keyModelOptions(picked), set=new Set(picked);
  const label=picked.length?`已选 ${picked.length} 个模型`:'全部模型（不限制）';
  return `<div class="msel" data-msel="keyModels">
    <button type="button" class="sel msel-trig" data-act="keyModelsToggle" aria-expanded="false" aria-haspopup="listbox">${h(label)}</button>
    <div class="msel-drop" hidden>
      ${list.length>6?'<div class="msel-search"><input type="search" class="inp" data-key-mq="1" placeholder="搜索模型名" aria-label="搜索模型名"></div>':''}
      <div class="msel-list" role="listbox" aria-multiselectable="true">
        ${list.length?list.map(name=>`<label class="msel-opt" data-mname="${h(name.toLowerCase())}"><input type="checkbox" class="chk" name="model_pick" value="${h(name)}" ${set.has(name)?'checked':''} data-key-mpick="1"><span class="mono">${h(name)}</span></label>`).join('')+'<div class="msel-empty mut small" data-key-mempty="1" hidden>没有匹配的模型</div>':'<div class="msel-empty mut small">暂无可用模型，留空默认允许全部模型</div>'}
      </div>
      ${list.length?`<div class="msel-foot"><span class="mut small" data-key-mcount="1">${picked.length?`已选 ${picked.length} / ${list.length}`:'未选择 = 全部模型'}</span><button type="button" class="btn sm ghost" data-act="keyModelsClear">清空（全部模型）</button></div>`:''}
    </div>
    <div class="msel-chips" data-key-mchips="1">${picked.map(name=>`<span class="tag accent mono">${h(name)}<button type="button" class="msel-x" data-act="keyModelRm" data-v="${h(name)}" aria-label="移除 ${h(name)}">×</button></span>`).join('')}</div>
  </div>`;
}
function syncKeyModelPicker(root){
  const box=root?.closest?.('[data-msel="keyModels"]')||$('#overlay [data-msel="keyModels"]');
  if(!box)return;
  const picked=[...box.querySelectorAll('input[name="model_pick"]:checked')].map(el=>el.value);
  const total=box.querySelectorAll('input[name="model_pick"]').length;
  const trig=box.querySelector('.msel-trig');
  if(trig)trig.textContent=picked.length?`已选 ${picked.length} 个模型`:'全部模型（不限制）';
  const cnt=box.querySelector('[data-key-mcount]');
  if(cnt)cnt.textContent=picked.length?`已选 ${picked.length} / ${total}`:'未选择 = 全部模型';
  const chips=box.querySelector('[data-key-mchips]');
  if(chips)chips.innerHTML=picked.map(name=>`<span class="tag accent mono">${h(name)}<button type="button" class="msel-x" data-act="keyModelRm" data-v="${h(name)}" aria-label="移除 ${h(name)}">×</button></span>`).join('');
}
OV.newKey=()=>({kind:'modal',title:'创建密钥',body:`<form class="ov-b pad stack" data-form="keyDo" id="ovf">${field('名称','<input class="inp" name="name" required autofocus maxlength="100" placeholder="例如：开发电脑">')}${field('自定义密钥（可选）','<input class="inp mono" name="custom_key" autocomplete="off" spellcheck="false" placeholder="留空自动生成 sk-relay-... 密钥">','长度不限，留空则由系统随机生成；自定义密钥仅支持不含空格的可打印 ASCII 字符。')}${S.role==='admin'?field('所属用户',`<select class="sel" name="user_id">${USERS.filter(u=>u.on).map(u=>`<option value="${u.id}" ${u.id===ME?'selected':''}>${h(u.name)} · ${h(u.email)}</option>`).join('')}</select>`):''}<div class="fgrid">${field('额度上限（美元）','<input class="inp mono" name="limit" inputmode="decimal" placeholder="不限">')}${field('每分钟请求数',`<input class="inp" name="rpm" type="number" min="1" max="100000" value="${D.settings.site?.default_rpm??60}">`)}${field('并发上限','<input class="inp" name="conc" type="number" min="0" max="1000" value="0">','0 跟随用户')}${field('有效期','<select class="sel" name="exp"><option value="0">永不过期</option><option value="30">30 天</option><option value="90">90 天</option></select>')}</div>${field('可用模型',keyModelPickerHtml([]),'不选则默认允许全部模型；选中后该密钥只能调用所选模型。')}${field('IP 白名单',`<input class="inp mono" name="ip" value="${h((D.settings.site?.default_allowed_ips||[]).join(', '))}" placeholder="留空不限，例如 192.0.2.0/24,2001:db8::1">`,'支持 IP 地址或 CIDR 网段。')}<div class="note">${ic('key')}<span>密钥采用加密保存，创建后可随时在密钥列表中再次复制；如怀疑泄露请立即重置或撤销。</span></div></form>`,foot:modalFoot('创建')});
OV.editKey=o=>{
  const k=KEYS.find(x=>x.id===o.id);
  if(!k)return {kind:'modal',title:'编辑密钥',body:'<div class="ov-b pad"><div class="empty">未找到密钥</div></div>',foot:'<button class="btn" data-act="closeOv">关闭</button>'};
  const patterns=(k.raw?.model_patterns||[]).includes('*')?[]:(k.raw?.model_patterns||[]);
  return {kind:'modal',title:`编辑密钥 · ${h(k.name)}`,body:`<form class="ov-b pad stack" data-form="keyEditDo" id="ovf">${field('名称',`<input class="inp" name="name" value="${h(k.name)}" required autofocus maxlength="100">`)}${field('更换自定义密钥（可选）','<input class="inp mono" name="custom_key" autocomplete="off" spellcheck="false" placeholder="留空保持当前密钥不变">','长度不限；填写后立即替换为新密钥，旧密钥随之失效。仅支持不含空格的可打印 ASCII 字符。')}<div class="fgrid">${field('额度上限（美元）',`<input class="inp mono" name="limit" inputmode="decimal" value="${k.raw.quota_micros==null?'':h(D.dollars(k.raw.quota_micros))}" placeholder="不限">`,'留空不限；不能小于已使用与已预留之和')}${field('每分钟请求数',`<input class="inp" name="rpm" type="number" min="1" max="100000" value="${k.rpm}">`)}${field('并发上限',`<input class="inp" name="conc" type="number" min="0" max="1000" value="${k.conc}">`,'0 跟随用户')}</div>${field('可用模型',keyModelPickerHtml(patterns),'不选则默认允许全部模型；选中后该密钥只能调用所选模型。')}${field('IP 白名单',`<input class="inp mono" name="ip" value="${h((k.raw.allowed_ips||[]).join(', '))}" placeholder="留空不限，例如 192.0.2.0/24,2001:db8::1">`,'支持 IP 地址或 CIDR 网段。')}</form>`,foot:modalFoot('保存')};
};
OV.keyDone=o=>({kind:'modal',title:'保存你的密钥',body:`<div class="ov-b pad"><p>「${h(o.name)}」的完整密钥：</p><div class="reveal" data-testid="created-key">${h(o.key)}</div><div class="note">${ic('info')}<span>后续也可以在密钥列表中点击「复制」再次获取完整密钥；若泄露请及时重置或撤销。</span></div></div>`,foot:`<button class="btn" data-act="copy" data-copy="${h(o.key)}">${ic('copy')}复制</button><button class="btn primary" data-act="closeOv">我已保存</button>`});
function imageVariantRow(provider, variant={}, editing=false) {
  const gemini=provider==='gemini';
  return `<div class="image-price-row" data-image-variant>
    ${field(gemini?'分辨率':'尺寸',`<input class="inp mono" data-image-field="size" value="${h(variant.size||(gemini?'1K':'1024x1024'))}" aria-label="图片尺寸" required>`)}
    ${gemini?field('宽高比',`<input class="inp mono" data-image-field="aspect_ratio" value="${h(variant.aspect_ratio||'1:1')}" aria-label="图片宽高比" required>`):field('质量',`<select class="sel" data-image-field="quality" aria-label="图片质量">${['low','medium','high','standard','hd'].map(q=>`<option value="${q}" ${q===(variant.quality||'medium')?'selected':''}>${q}</option>`).join('')}</select>`)}
    ${field('标价（美元 / 张）',`<input class="inp mono" data-image-field="price" inputmode="decimal" value="${h(D.dollars(variant.price_micros||0))}" aria-label="每张图片标价" required>`)}
    <div data-edit-price ${editing?'':'hidden'}>${field('编辑标价（美元 / 张）',`<input class="inp mono" data-image-field="edit_price" inputmode="decimal" value="${variant.edit_price_micros==null?'':h(D.dollars(variant.edit_price_micros))}" aria-label="每张编辑标价" ${editing?'required':''}>`)}</div>
    <button type="button" class="btn sm ghost danger" data-act="imagePriceRemove" aria-label="移除图片规格">移除</button>
  </div>`;
}
function tryMicros(value){
  const text=String(value??'').trim();
  if(!text)return null;
  try{return micros(text);}catch(_){return null;}
}
function modelIsZeroPrice(r){
  const img=r?.config?.image_generation;
  if(img){
    if(simpleImageConfig(img))return img.price_micros===0||img.edit_price_micros===0;
    return (img.variants||[]).some(v=>v.price_micros===0||(img.editing&&v.edit_price_micros===0));
  }
  return !Number(r?.prices?.input)&&!Number(r?.prices?.output);
}
function formNeedsFreeConfirm(form){
  const provider=val(form,'image_provider');
  if(!provider){
    const pin=tryMicros(val(form,'input')),pout=tryMicros(val(form,'output'));
    if(pin==null||pout==null)return true;
    return pin===0&&pout===0;
  }
  if(val(form,'image_pricing_mode')==='passthrough'){
    const p=tryMicros(val(form,'image_price'));
    const eText=val(form,'image_edit_price').trim(),e=eText?tryMicros(eText):null;
    if(p==null||(eText&&e==null))return true;
    return p===0||e===0;
  }
  const editing=!!form.elements.namedItem('image_edit_enabled')?.checked;
  const rows=[...form.querySelectorAll('[data-image-variant]')];
  if(!rows.length)return true;
  return rows.some(row=>{
    const p=tryMicros(row.querySelector('[data-image-field="price"]')?.value);
    if(p==null||p===0)return true;
    if(editing){
      const e=tryMicros(row.querySelector('[data-image-field="edit_price"]')?.value);
      if(e==null||e===0)return true;
    }
    return false;
  });
}
function syncFreeConfirm(form){
  if(!form||form.dataset?.form!=='modelDo')return;
  const box=form.querySelector('[data-free-confirm]');
  if(box)box.hidden=!formNeedsFreeConfirm(form);
}
function imageRouteConflictHtml(modelName,provider){
  if(!modelName||modelName==='new'||!['openai','gemini'].includes(provider))return '';
  const m=MODELS.find(x=>x.name===modelName);
  if(!m)return '';
  const routes=(S.routeDirty&&S.routeEditModel===modelName&&S.routeEdit)?S.routeEdit:(m.routes||[]);
  const bad=[],seen=new Set();
  for(const r of routes.flat()){
    const c=chan(r.channel_id);
    if(c&&c.proto!==provider&&!seen.has(c.id)){seen.add(c.id);bad.push(`${c.name}（${PROTO[c.proto]||c.proto}）`);}
  }
  if(!bad.length)return '';
  return `<div class="note warn">${ic('alert',15)}<span>当前模型已绑定不兼容协议的渠道：${h(bad.join('、'))}。保存为 ${h(PROTO[provider]||provider)} 生图模型前，请先在路由编辑器中更换或移除上述渠道。</span></div>`;
}
function initRouteChannelOptions(provider,selectedId=''){
  return '<option value="">暂不绑定渠道</option>'+CHANNELS.map(ch=>{
    const bad=Boolean(provider&&ch.proto!==provider);
    return `<option value="${ch.id}" ${ch.id===selectedId&&!bad?'selected':''} ${bad?'disabled':''}>${h(ch.name)}（${h(PROTO[ch.proto]||ch.proto)}）${ch.enabled?'':'（已停用）'}${bad?'（协议不兼容）':''}</option>`;
  }).join('');
}
function syncInitRoute(form,provider,autoFillUp=false){
  const sel=form?.elements?.namedItem('init_channel_id');
  if(!sel)return;
  const prev=sel.value,prevCh=chan(prev);
  const keep=prev&&prevCh&&(!provider||prevCh.proto===provider)?prev:'';
  if(sel.tagName==='SELECT'&&!autoFillUp){
    sel.innerHTML=initRouteChannelOptions(provider,keep);
    sel.value=keep;
  }
  const chId=sel.value,ch=chan(chId),avail=ch?.avail||[];
  form.querySelectorAll('[data-init-route-extra]').forEach(el=>{el.hidden=!chId;});
  const dl=form.querySelector('#init-route-up-list');
  if(dl)dl.innerHTML=avail.map(n=>`<option value="${h(n)}">`).join('');
  const upInput=form.elements.namedItem('init_upstream_model');
  if(upInput){
    if(!chId)upInput.value='';
    else if(autoFillUp&&!upInput.value.trim()){
      const pub=val(form,'name').trim();
      const exact=pub&&(avail.find(m=>m===pub)||avail.find(m=>m.toLowerCase()===pub.toLowerCase()));
      upInput.value=exact||avail[0]||pub||'';
    }
  }
}
function imagePricingModeField(simple){return field('计价设置',`<select class="sel" name="image_pricing_mode" data-image-mode><option value="passthrough" ${simple?'selected':''}>简单：所有规格统一按张计价</option><option value="configured" ${simple?'':'selected'}>高级：按尺寸 / 质量分别定价</option></select>`);}
function imagePricingEditor(config,warnHtml=''){
  if(config&&!simpleImageConfig(config))return configuredImagePricingEditor(config);
  const provider=config?.provider||'';
  return `<div data-image-editor>${field('模型用途',`<select class="sel" name="image_provider" data-image-provider><option value="">文本 / 多模态对话（按 token）</option><option value="openai" ${provider==='openai'?'selected':''}>OpenAI 文生图（按张）</option><option value="gemini" ${provider==='gemini'?'selected':''}>Gemini 文生图（按张）</option></select>`,'生图请选择对应供应商。渠道、路由和文本模型设置保持原用法。')}
    ${provider?`<div class="stack" data-image-pricing>${imagePricingModeField(true)}${warnHtml}
      ${field('每张图片标价（美元）',`<input class="inp mono" name="image_price" inputmode="decimal" value="${config?.price_micros==null?'':h(D.dollars(config.price_micros))}" placeholder="填写每张价格" required>`,'生成与编辑默认同价；所有尺寸、质量及伴随文字都包含在此价格中，用户实付再乘分组倍率。')}
      <p class="note">尺寸、质量、参考图和多轮参数由调用方传入，无需逐项开启。省略生成参数时由上游决定；实际能力取决于渠道。平台保留额度和资源限制。</p>
      <details ${config?.edit_price_micros!=null?'open':''}><summary>可选设置</summary><div class="fgrid">${field('编辑单价（留空同生成价）',`<input class="inp mono" name="image_edit_price" inputmode="decimal" value="${config?.edit_price_micros==null?'':h(D.dollars(config.edit_price_micros))}">`)}${field('每次最多图片数',`<input class="inp" name="image_max" type="number" min="1" max="${provider==='gemini'?1:4}" value="${config?.max_images||(provider==='gemini'?1:4)}">`,'Images 最多四张；Responses 与 Gemini 每轮一张。')}</div></details>
      <p class="hint">多轮最多四轮，参考图合计最多四张。非流式返回内嵌图片；编辑和续改独立计费。高级定价保留已有规格规则。</p>
    </div>`:''}</div>`;
}
function imageDescriptionButtons(provider){
  if(provider==='openai')return '<button type="button" class="btn sm" data-act="imageDescription" data-api="images">插入 Images 示例</button><button type="button" class="btn sm" data-act="imageDescription" data-api="responses">插入 Responses 生图示例</button>';
  if(provider==='gemini')return '<button type="button" class="btn sm" data-act="imageDescription" data-api="gemini">插入 Gemini 生图示例</button>';
  return '';
}
function imageRequestExample(provider,model,api='images'){
  if(provider==='gemini')return {model,contents:[{role:'user',parts:[{text:'画一片绿色叶子'}]}],generationConfig:{responseModalities:['TEXT','IMAGE']}};
  if(api==='responses')return {model,input:'画一片绿色叶子',tools:[{type:'image_generation'}],tool_choice:{type:'image_generation'},max_tool_calls:1,parallel_tool_calls:false,store:true};
  return {model,prompt:'画一片绿色叶子',n:1};
}
ACT.imageDescription=button=>{
  const form=button.closest('form'),provider=val(form,'image_provider');
  if(!provider)throw new Error('请先在上方「模型用途」中选择 OpenAI 或 Gemini 文生图');
  const model=val(form,'name').trim()||'本站公开模型名',api=button.dataset.api||(provider==='gemini'?'gemini':'images');
  const path=provider==='gemini'?`POST /v1beta/models/${model}:generateContent`:api==='responses'?'POST /v1/responses':'POST /v1/images/generations';
  const note=provider==='gemini'?'可在 generationConfig.imageConfig 传入 imageSize、aspectRatio；多轮时携带完整 contents 和模型签名。':api==='responses'?'可在 image_generation 工具中传入 model、size、quality。路由须填写支持图片工具的主对话模型；续改传 previous_response_id。':'可传 size、quality、n 等原生参数；参考图使用 /v1/images/edits。';
  const snippet=path+'\n'+JSON.stringify(imageRequestExample(provider,model,api),null,2)+'\n'+note+'\n未提供生成参数时由上游决定；请按实际渠道支持填写。';
  const area=form.elements.namedItem('description');
  if(area.value.includes(snippet)){toast('该示例已在说明中');return;}
  area.value+=(area.value?'\n\n':'')+snippet;
};
function configuredImagePricingEditor(config) {
  const provider=config?.provider||'';
  return `<div data-image-editor>${field('模型用途',`<select class="sel" name="image_provider" data-image-provider><option value="">文本 / 多模态对话（按 token）</option><option value="openai" ${provider==='openai'?'selected':''}>OpenAI 文生图（按张）</option><option value="gemini" ${provider==='gemini'?'selected':''}>Gemini 文生图（按张）</option></select>`)}
    <div data-image-pricing ${provider?'':'hidden'} class="stack">${imagePricingModeField(false)}
      <div class="hint">按完整返回的图片张数收费，附带文字包含在图片价内。实际售价 = 每张标价 × 模型分组倍率；渠道成本单独按渠道成本倍率记录。第一行是默认规格。</div>
      ${field('每次最多图片数',`<input class="inp" name="image_max" type="number" min="1" max="${provider==='gemini'?1:4}" value="${config?.max_images||1}" aria-label="每次最多图片数">`,'OpenAI 最多 4 张，Gemini 每次 1 张。')}
      <label class="tag pick"><input type="checkbox" name="image_edit_enabled" data-image-edit-enabled ${config?.editing?'checked':''}>开启参考图与图片编辑</label>
      <div data-image-edit-options ${config?.editing?'':'hidden'} class="fgrid">${field('最多参考图',`<input class="inp" name="image_edit_max" type="number" min="1" max="4" value="${config?.editing?.max_input_images||1}">`)}<label class="tag pick" data-mask-option ${provider==='gemini'||config?.responses?'hidden':''}><input type="checkbox" name="image_edit_masks" ${config?.editing?.masks?'checked':''}>允许 PNG 遮罩（OpenAI）</label></div>
      ${provider==='openai'?field('OpenAI 生图接口',`<select class="sel" name="image_api" data-image-api><option value="images" ${config?.responses?'':'selected'}>Images 生成 / 编辑</option><option value="responses" ${config?.responses?'selected':''}>Responses 图片工具</option></select>`):'<input type="hidden" name="image_api" value="gemini">'}
      <div data-responses-options ${config?.responses?'':'hidden'}>${field('图片工具型号',`<input class="inp mono" name="image_tool_model" value="${h(config?.responses?.tool_model||'')}" placeholder="供应商支持的图片模型">`,'路由填写主对话模型；这里填写图片工具型号。每张价格需包含主模型文字费用，且每轮只能生成一张。')}</div>
      <label class="tag pick"><input type="checkbox" name="image_conversation_enabled" data-image-conversation-enabled ${config?.conversation?'checked':''}>开启多轮图片对话</label>
      <div data-conversation-options ${config?.conversation?'':'hidden'}>${field('最多对话轮数',`<input class="inp" name="image_conversation_turns" type="number" min="2" max="4" value="${config?.conversation?.max_turns||3}">`,'含首轮，最多四轮。须开启编辑并填写编辑标价；OpenAI 需选择 Responses，每轮一张。')}</div>
      <div data-image-rows>${(config?.variants||[{}]).map(v=>imageVariantRow(provider||'openai',v,!!config?.editing)).join('')}</div>
      <button class="btn sm" type="button" data-act="imagePriceAdd">添加图片规格</button>
      <p class="hint">尺寸、质量和分辨率须由实际模型支持。OpenAI 可填写 1024x1024、1536x1024 等明确尺寸；Gemini 可填写 512、1K、2K、4K。保存后在路由中选择相同供应商的渠道。</p>
    </div></div>`;
}
function readImagePricing(form) {
  const provider=val(form,'image_provider');
  if(!provider)return null;
  if(val(form,'image_pricing_mode')==='passthrough'){
    const edit=val(form,'image_edit_price').trim();
    return {mode:'passthrough',provider,price_micros:micros(val(form,'image_price'),'每张图片标价'),...(edit?{edit_price_micros:micros(edit,'编辑单价')}:{}),max_images:num(val(form,'image_max'),'最多图片数',1,provider==='gemini'?1:4)};
  }
  const editing=!!form.elements.namedItem('image_edit_enabled')?.checked;
  const variants=[...form.querySelectorAll('[data-image-variant]')].map(row=>{
    const value=key=>row.querySelector(`[data-image-field="${key}"]`)?.value.trim()||'';
    return {size:value('size'),quality:provider==='openai'?value('quality'):'',aspect_ratio:provider==='gemini'?value('aspect_ratio'):'',price_micros:micros(value('price'),'图片标价'),...(editing?{edit_price_micros:micros(value('edit_price'),'编辑标价')}:{})};
  });
  if(!variants.length)throw new Error('至少配置一个图片规格');
  const responses=provider==='openai'&&val(form,'image_api')==='responses'?{tool_model:val(form,'image_tool_model').trim()}:null;
  const conversation=form.elements.namedItem('image_conversation_enabled')?.checked?{max_turns:num(val(form,'image_conversation_turns'),'对话轮数',2,4)}:null;
  if(responses&&!responses.tool_model)throw new Error('请填写实际图片工具型号');
  if(conversation&&(!editing||provider==='openai'&&!responses))throw new Error('多轮对话需要开启图片编辑；OpenAI 需选择 Responses 图片工具');
  if((responses||conversation)&&val(form,'image_max')!=='1')throw new Error('图片工具与多轮对话每轮只支持一张');
  if(responses&&form.elements.namedItem('image_edit_masks')?.checked)throw new Error('Responses 图片工具不支持遮罩，请关闭遮罩');
  return {provider,responses,conversation,max_images:num(val(form,'image_max'),'图片数上限',1,provider==='gemini'?1:4),variants,editing:editing?{max_input_images:num(val(form,'image_edit_max'),'参考图数量',1,4),masks:provider==='openai'&&!!form.elements.namedItem('image_edit_masks')?.checked}:null};
}
ACT.imagePriceAdd=button=>{
  const form=button.closest('form'),rows=form.querySelector('[data-image-rows]');
  if(rows.children.length>=32)throw new Error('最多配置 32 个图片规格');
  rows.insertAdjacentHTML('beforeend',imageVariantRow(val(form,'image_provider'),{},!!form.elements.namedItem('image_edit_enabled')?.checked));
  syncFreeConfirm(form);
};
ACT.imagePriceRemove=button=>{
  const form=button.closest('form'),row=button.closest('[data-image-variant]');
  if(row.parentElement.children.length<=1)throw new Error('至少保留一个图片规格');
  row.remove();
  syncFreeConfirm(form);
};
document.addEventListener('change',event=>{
  const select=event.target;
  if(select.matches?.('[data-init-ch]')){
    const form=select.closest('form');
    syncInitRoute(form,val(form,'image_provider'),true);
    return;
  }
  if(select.matches?.('[data-image-mode]')){
    const form=select.closest('form'),provider=val(form,'image_provider'),simple=select.value==='passthrough';
    if(simple){
      const variants=[...form.querySelectorAll('[data-image-variant]')].map(row=>{
        const v=k=>row.querySelector(`[data-image-field="${k}"]`)?.value.trim()||'';
        const pm=tryMicros(v('price')),em=tryMicros(v('edit_price'));
        return {size:v('size'),quality:provider==='openai'?v('quality'):'',aspect_ratio:provider==='gemini'?v('aspect_ratio'):'',...(pm!=null?{price_micros:pm}:{}),...(em!=null?{edit_price_micros:em}:{})};
      });
      const editingOn=!!form.elements.namedItem('image_edit_enabled')?.checked;
      const toolModel=val(form,'image_tool_model').trim();
      const convOn=!!form.elements.namedItem('image_conversation_enabled')?.checked;
      form._advancedImageSnapshot={
        provider,
        max_images:Math.max(1,parseInt(val(form,'image_max')||'1',10)||1),
        editing:editingOn?{max_input_images:Math.max(1,parseInt(val(form,'image_edit_max')||'1',10)||1),masks:!!form.elements.namedItem('image_edit_masks')?.checked}:null,
        responses:provider==='openai'&&val(form,'image_api')==='responses'?{tool_model:toolModel}:null,
        conversation:convOn?{max_turns:Math.max(2,parseInt(val(form,'image_conversation_turns')||'3',10)||3)}:null,
        variants:variants.length?variants:[{}],
      };
      const firstPrice=variants[0]?.price_micros;
      const firstEdit=editingOn?variants[0]?.edit_price_micros:null;
      const hasComplex=variants.length>1||Boolean(toolModel)||convOn;
      const config={mode:'passthrough',provider,max_images:provider==='gemini'?1:4,...(firstPrice!=null?{price_micros:firstPrice}:{}),...(firstEdit!=null?{edit_price_micros:firstEdit}:{})};
      const warnHtml=hasComplex?`<div class="note warn" data-image-mode-warn>${ic('alert',15)}<span>已从高级模式切回简单模式，原有 ${variants.length} 项规格${toolModel?'及工具型号配置':''}将在保存后替换为统一单价；切回高级模式可恢复未保存的高级配置。</span></div>`:'';
      form.querySelector('[data-image-editor]').outerHTML=imagePricingEditor(config,warnHtml);
      if(hasComplex)toast('已切回简单模式，原高级规格将在保存后替换','warning');
    }else{
      const pm=tryMicros(val(form,'image_price')),em=tryMicros(val(form,'image_edit_price'));
      const snap=form._advancedImageSnapshot&&form._advancedImageSnapshot.provider===provider?structuredClone(form._advancedImageSnapshot):null;
      let config;
      if(snap){
        if(snap.variants?.length){
          if(pm!=null)snap.variants[0].price_micros=pm;
          if(em!=null){snap.editing=snap.editing||{max_input_images:1,masks:false};snap.variants[0].edit_price_micros=em;}
        }
        config=snap;
      }else{
        config={provider,max_images:1,...(em!=null?{editing:{max_input_images:1,masks:false}}:{}),variants:[{...(pm!=null?{price_micros:pm}:{}),...(em!=null?{edit_price_micros:em}:{})}]} ;
      }
      form.querySelector('[data-image-editor]').outerHTML=imagePricingEditor(config);
    }
    syncFreeConfirm(form);
    return;
  }
  if(select.matches?.('[data-image-edit-enabled]')){
    const form=select.closest('form');form.querySelector('[data-image-edit-options]').hidden=!select.checked;
    for(const row of form.querySelectorAll('[data-edit-price]')){row.hidden=!select.checked;row.querySelector('input').required=select.checked;}
    syncFreeConfirm(form);return;
  }
  if(select.matches?.('[data-image-api]')){
    const form=select.closest('form'),responses=select.value==='responses';
    form.querySelector('[data-responses-options]').hidden=!responses;
    form.querySelector('[data-mask-option]').hidden=responses;
    if(responses){form.elements.namedItem('image_max').value='1';form.elements.namedItem('image_edit_masks').checked=false;}
    return;
  }
  if(select.matches?.('[data-image-conversation-enabled]')){
    const form=select.closest('form');form.querySelector('[data-conversation-options]').hidden=!select.checked;
    if(select.checked)form.elements.namedItem('image_max').value='1';return;
  }
  if(!select.matches?.('[data-image-provider]'))return;
  const form=select.closest('form'),provider=select.value;
  form._advancedImageSnapshot=null;
  const textPricing=form.querySelector('[data-text-pricing]');
  if(textPricing)textPricing.hidden=!!provider;
  for(const key of ['input','output','cache_read','cache_write']){const el=form.elements.namedItem(key);if(el)el.required=!provider;}
  const textOnly=form.querySelector('[data-text-only]');
  if(textOnly)textOnly.hidden=!!provider;
  const instructions=form.querySelector('[data-image-description]');
  if(instructions){instructions.innerHTML=imageDescriptionButtons(provider);instructions.hidden=!provider;}
  form.querySelector('[data-image-editor]').outerHTML=imagePricingEditor(provider?{mode:'passthrough',provider,max_images:provider==='gemini'?1:4}:null);
  const conflict=form.querySelector('[data-image-route-conflict]');
  if(conflict)conflict.innerHTML=imageRouteConflictHtml(form.dataset.modelId,provider);
  const freeBox=form.elements.namedItem('free_ok');if(freeBox)freeBox.checked=false;
  syncInitRoute(form,provider,false);
  syncFreeConfirm(form);
});
function clearPlayConversation(){S.playImageConversation=null;S.playContinue=false;}
function resetPlayContext(){
  ++UI.playGeneration;UI.stream?.abort();UI.stream=null;S.playing=false;
  clearPlayImages();clearPlayImageInputs();clearPlayConversation();S.playImageOperation='generate';S.playOut='';S.playMeta=null;S.playPrompt='';S.playSys='';S.playRequestJSON='';S.playRequestMode='form';
}
function imageConversationMatches(history){
  return history&&history.account===API.user?.id&&history.model===S.playModel&&history.user===(S.role==='admin'?(S.playUser||ME):API.user?.id)&&history.channel===S.playCh;
}
function acceptImageConversation(value,body){
  const config=imagePlayConfig(MODELS.find(m=>m.name===body.model),body.protocol);
  if(!config?.conversation||body.protocol==='responses'&&body.store===false){clearPlayConversation();return;}
  const prior=S.playContinue?S.playImageConversation:null;
  const history={model:body.model,account:API.user?.id,user:body.user_id||API.user?.id,channel:S.playCh,turn:(prior?.turn||0)+1};
  if(body.protocol==='responses'){
    if(typeof value.id!=='string')throw new Error('图片响应缺少对话标识');history.responseId=value.id;history.tool=body.tools?.[0];
  }else{
    const content=value.candidates?.[0]?.content;
    if(!content||content.role!=='model')throw new Error('图片响应缺少完整对话内容');
    history.contents=[...body.contents,content];history.generationConfig=body.generationConfig;
  }
  S.playImageConversation=history;
}
function playConversationInfo(config){
  if(!config?.conversation)return '';
  const history=imageConversationMatches(S.playImageConversation)?S.playImageConversation:null;
  return `<div class="image-conversation note" data-testid="image-conversation">${history?`已完成 ${history.turn} / ${config.conversation.max_turns} 轮。${history.turn>=config.conversation.max_turns?'已达到轮数上限，请新建图片对话。':S.playContinue?'下次发送沿用本次对话，按编辑单价结算。':'可点击结果下方「沿用对话修改」。'}`:'每轮独立计费；生成后可沿用对话继续修改。'}${history?'<button class="btn sm" data-act="playNewConversation">新建图片对话</button>':''}</div>`;
}
ACT.playContinueImage=()=>{
  const config=imagePlayConfig(MODELS.find(m=>m.name===S.playModel)),history=S.playImageConversation;
  if(S.playing||S.playUploading)return;
  if(!config?.conversation||!imageConversationMatches(history))throw new Error('对话已失效，请新建图片对话');
  if(history.turn>=config.conversation.max_turns)throw new Error('已达到轮数上限，请新建图片对话');
  clearPlayImageInputs();S.playRequestMode='form';S.playRequestJSON='';S.playContinue=true;S.playImageOperation='edit';S.playPrompt='';render();
};
ACT.playNewConversation=()=>{resetPlayContext();S.playImageOperation='generate';S.playPrompt='';render();};
function clearPlayImageInputs(){
  ++UI.imageUploadGeneration;for(const file of [...(S.playInputFiles||[]),S.playMask].filter(Boolean))URL.revokeObjectURL(file.url);
  S.playInputFiles=[];S.playMask=null;S.playUploading=false;
}
function playImageInputs(config){
  return `<div class="image-inputs stack"><label>参考图片（最多 ${config.editing.max_input_images} 张）<input class="inp" type="file" accept="image/png,image/jpeg,image/webp" multiple data-image-upload="reference" ${S.playing||S.playUploading?'disabled':''}></label><p class="hint">每张最多 5 MiB，含遮罩总共最多 16 MiB。文件仅随本次编辑请求发送，不存入图片库。</p><div class="image-input-previews">${(S.playInputFiles||[]).map((file,index)=>`<figure><img src="${h(file.url)}" alt="参考图片 ${index+1}"><figcaption>${h(file.name)}<button class="btn sm" data-act="playInputRemove" data-index="${index}" ${S.playing?'disabled':''}>移除</button></figcaption></figure>`).join('')}</div>${config.editing.masks?`<label>透明 PNG 遮罩（可选）<input class="inp" type="file" accept="image/png" data-image-upload="mask" ${S.playing||S.playUploading?'disabled':''}></label><p class="hint">遮罩须与第一张参考图同尺寸，透明区域表示需要修改的区域。</p>${S.playMask?`<div class="image-mask"><img src="${h(S.playMask.url)}" alt="编辑遮罩"><span>${h(S.playMask.name)}</span><button class="btn sm" data-act="playMaskRemove" ${S.playing?'disabled':''}>移除遮罩</button></div>`:''}`:''}${S.playUploading?'<p role="status">正在读取图片…</p>':''}</div>`;
}
function imageDataUrl(blob){return new Promise((resolve,reject)=>{const reader=new FileReader();reader.onload=()=>resolve(reader.result);reader.onerror=()=>reject(new Error('图片读取失败'));reader.readAsDataURL(blob);});}
async function uploadPlayImages(files,mask=false){
  const config=imagePlayConfig(MODELS.find(m=>m.name===S.playModel));
  if(S.playing||!config?.editing||S.playImageOperation!=='edit')throw new Error('请先选择图片编辑');
  if(!files.length)return;
  if(mask&&(!config.editing.masks||files.length!==1))throw new Error('此模型不支持该遮罩');
  if(!mask&&S.playInputFiles.length+files.length>config.editing.max_input_images)throw new Error('参考图数量超过模型上限');
  for(const file of files)if(!file.size||file.size>5*1024*1024||!(mask?['image/png']:['image/png','image/jpeg','image/webp']).includes(file.type))throw new Error('图片须为 PNG/JPEG/WebP，单张最多 5 MiB；遮罩须为 PNG');
  const retained=mask?S.playInputFiles:[...S.playInputFiles,S.playMask].filter(Boolean);
  if(retained.reduce((sum,file)=>sum+file.size,0)+files.reduce((sum,file)=>sum+file.size,0)>16*1024*1024)throw new Error('参考图和遮罩总大小最多 16 MiB');
  const generation=++UI.imageUploadGeneration,account=API.user?.id,model=S.playModel;
  const current=()=>generation===UI.imageUploadGeneration&&account===API.user?.id&&model===S.playModel;
  S.playUploading=true;render();const prepared=[];
  try{
    for(const file of files){const data=await imageDataUrl(file);if(!current())return;prepared.push({data,mimeType:file.type,size:file.size,name:file.name||'生成结果',url:URL.createObjectURL(file)});}
    if(mask){if(S.playMask)URL.revokeObjectURL(S.playMask.url);S.playMask=prepared[0];}else S.playInputFiles.push(...prepared);
    prepared.length=0;
  }finally{for(const file of prepared)URL.revokeObjectURL(file.url);if(current()){S.playUploading=false;render();}}
}
document.addEventListener('change',event=>{
  const kind=event.target?.dataset?.imageUpload;if(!kind)return;
  const files=[...event.target.files];event.target.value='';uploadPlayImages(files,kind==='mask').catch(error=>toast(ferror(error),'critical'));
});
ACT.playInputRemove=button=>{if(S.playing||S.playUploading)return;const [file]=S.playInputFiles.splice(Number(button.dataset.index),1);if(file)URL.revokeObjectURL(file.url);if(S.playMask){URL.revokeObjectURL(S.playMask.url);S.playMask=null;}render();};
ACT.playMaskRemove=()=>{if(S.playing||S.playUploading)return;if(S.playMask)URL.revokeObjectURL(S.playMask.url);S.playMask=null;render();};
ACT.playEditResult=async button=>{
  if(S.playing||S.playUploading)return;const image=S.playImages[Number(button.dataset.index)];
  if(!image||!imagePlayConfig(MODELS.find(m=>m.name===image.model))?.editing)throw new Error('该模型尚未开启图片编辑');
  if(image.blob.size>5*1024*1024)throw new Error('此结果超过 5 MiB，请下载并压缩后重新上传');
  clearPlayConversation();clearPlayImageInputs();S.playRequestMode='form';S.playRequestJSON='';S.playMode='image';S.playModel=image.model;S.playImageOperation='edit';S.playImageVariant='0';S.playImageCount='1';S.playImageAPI='images';S.playCh='auto';
  await uploadPlayImages([image.blob]);toast('已作为参考图，请输入修改要求后发送');
};
function clearPlayImages(){
  for(const image of S.playImages||[])URL.revokeObjectURL(image.url);
  S.playImages=[];
}
function acceptPlayImages(value,model=S.playModel){
  const entries=value.data?.filter(item=>typeof item.b64_json==='string').map(item=>({data:item.b64_json}))||value.candidates?.[0]?.content?.parts?.filter(part=>part.inlineData&&!part.thought).map(part=>part.inlineData)||value.output?.filter(part=>part.type==='image_generation_call'&&typeof part.result==='string').map(part=>({data:part.result}))||[];
  const result=[];
  try{
    for(const [index,entry] of entries.entries()){
      const raw=atob(entry.data),bytes=Uint8Array.from(raw,c=>c.charCodeAt(0));
      const type=entry.mimeType||(bytes[0]===137?'image/png':bytes[0]===255?'image/jpeg':'image/webp');
      if(!['image/png','image/jpeg','image/webp'].includes(type))throw new Error('图片格式不受支持');
      const extension=type==='image/jpeg'?'jpg':type.slice(6);
      const blob=new Blob([bytes],{type});result.push({blob,model,url:URL.createObjectURL(blob),filename:`center-ai-${index+1}.${extension}`});
    }
    S.playImages=result;
  }catch(error){for(const image of result)URL.revokeObjectURL(image.url);throw error;}
  return result.length;
}
function playImageGallery(){
  if(!S.playImages?.length)return '';
  return `<div class="image-results">${S.playImages.map((image,index)=>`<figure><img src="${h(image.url)}" alt="生成图片 ${index+1}" data-testid="generated-image"><figcaption><span>图片 ${index+1}</span><span class="image-result-actions">${imagePlayConfig(MODELS.find(m=>m.name===image.model))?.editing?`<button class="btn sm" data-act="playEditResult" data-index="${index}" ${S.playing||S.playUploading?'disabled':''}>继续编辑</button>`:''}<a class="btn sm" href="${h(image.url)}" download="${h(image.filename)}" data-testid="download-image">下载图片</a></span></figcaption></figure>`).join('')}</div>${imageConversationMatches(S.playImageConversation)?`<div class="image-conversation-actions"><button class="btn" data-act="playContinueImage" ${S.playing||S.playUploading||S.playImageConversation.turn>=(imagePlayConfig(MODELS.find(m=>m.name===S.playModel))?.conversation?.max_turns||0)?'disabled':''}>沿用对话修改</button></div>`:''}<p class="hint">请及时下载；刷新页面或退出登录后，本次图片预览会清除。</p>`;
}

OV.model=o=>{
  const isNew=o.id==='new';
  const r=MODELS.find(m=>m.name===o.id)?.raw||{name:S.modelSeedName||'',group_id:null,enabled:true,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:D.defaultModelCapabilities(),config:{vendor:'other',concurrency:100,context_window:128000,max_output_tokens:4096,description:'',upstream_client:''}};
  const upClient=r.config?.upstream_client||'';
  const imgConfig=r.config?.image_generation||null;
  const imgProvider=imgConfig?.provider||'';
  const isImage=Boolean(imgProvider);
  const zeroPrice=modelIsZeroPrice(r);
  const initFreeChecked=!isNew&&zeroPrice;
  const descId='model-desc-ta';
  return {kind:'modal wide',title:isNew?'添加模型':'编辑模型',body:`<form class="ov-b pad stack" data-form="modelDo" data-price-mode="${isNew?'new':'edit'}" data-model-id="${h(o.id)}" id="ovf">
    <div class="fgrid">${field('公开模型名',`<input class="inp mono" name="name" data-price-key value="${h(r.name)}" required ${isNew?'autofocus':'readonly'}>`)}${field('定价分组',`<select class="sel" name="group_id">${GROUPS.map(g=>`<option value="${g.id}" ${(r.group_id?g.id===r.group_id:g.name==='default')?'selected':''}>${h(g.name)} ×${g.rate}</option>`).join('')}</select>`)}${field('厂商标识',`<input class="inp" name="vendor" value="${h(r.config.vendor||'other')}">`)}${field('状态',`<select class="sel" name="enabled"><option value="true" ${r.enabled?'selected':''}>启用</option><option value="false" ${r.enabled?'':'selected'}>停用</option></select>`)}</div>
    ${imagePricingEditor(imgConfig)}
    <div data-image-route-conflict>${imageRouteConflictHtml(o.id,imgProvider)}</div>
    <div data-text-pricing ${isImage?'hidden':''}><div class="sect">标价（美元 / 百万 token）</div><div class="fgrid c4">${[['input','输入'],['output','输出'],['cache_read','缓存读取'],['cache_write','缓存写入']].map(([k,n])=>field(n,`<input class="inp mono" name="${k}" data-price-field="${k}" inputmode="decimal" value="${D.dollars(r.prices[k])}" ${isImage?'':'required'}>`)).join('')}</div><div class="hint" data-price-status aria-live="polite">${Array.isArray(D.catalog?.items)?'填写模型名后会自动匹配内置价格表并填入标价，之后仍可手动修改。':'内置价格表未加载，请手动填写标价。'}</div><div data-price-apply hidden><button class="btn sm" type="button" data-act="priceApply">套用价格表价格</button></div><div class="hint">用户价格 = 标价 × 定价分组倍率；渠道成本 = 标价 × 渠道成本倍率。标价为 0 时用户扣费和渠道成本都记为 0。价格表只用于预填，计费始终按这里保存的标价。</div></div>
    <div data-free-confirm ${zeroPrice?'':'hidden'}><label class="tag pick"><input type="checkbox" name="free_ok" value="yes" ${initFreeChecked?'checked':''}>确认零价规格或零价模型免费提供</label></div>
    <div class="fgrid">${field('模型并发',`<input class="inp" name="concurrency" value="${r.config.concurrency||100}" type="number" min="1">`)}</div>
    <div data-text-only class="stack" ${isImage?'hidden':''}>
      <div class="fgrid">${field('上下文上限',`<input class="inp" name="context_window" data-limit-field="context_window" value="${r.config.context_window||128000}" type="number" min="1">`)}${field('最大输出 token',`<input class="inp" name="max_output_tokens" data-limit-field="max_output_tokens" value="${r.config.max_output_tokens||4096}" type="number" min="1">`,'请求可指定的输出上限')}${field('默认输出 token',`<input class="inp" name="default_output_tokens" data-limit-field="default_output_tokens" value="${r.config.default_output_tokens??''}" type="number" min="1" placeholder="同最大输出">`,'请求未指定输出上限时使用，并按它预留额度')}</div>
      <div class="field"><div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap"><span class="flabel">能力</span><button type="button" class="btn sm ghost" data-act="saveDefaultModelCaps" title="把当前勾选的能力保存为新建模型时的默认能力">设为新建默认能力</button></div><div class="tags wrap">${MODEL_CAP_LIST.map(([k,n])=>`<label class="tag pick"><input type="checkbox" name="capability" value="${k}" ${r.capabilities.includes(k)?'checked':''}>${n}</label>`).join('')}</div><div class="hint">新建模型与批量上线默认能力可在「设置 → 模型默认能力」修改，或点右上角「设为新建默认能力」直接保存当前勾选。</div></div>
    </div>
    ${clientPicker('model',upClient,'跟随渠道或原请求（默认）')}
    <div class="field"><div class="model-desc-bar"><label for="${descId}">使用说明与参数示例</label><div class="model-desc-acts" data-image-description ${isImage?'':'hidden'}>${imageDescriptionButtons(imgProvider)}</div></div><textarea id="${descId}" class="inp ta" name="description" rows="6" placeholder="写给调用者看的说明，可包含请求 JSON。内容不会被平台自动执行。">${h(r.config.description||'')}</textarea></div>
    ${isNew&&CHANNELS.length?`<div class="init-route-box" data-init-route><div class="sect">初始路由（可选）</div><div class="hint">留空则先创建模型，保存后再在路由页配置。</div><div class="fgrid">${field('绑定渠道',`<select class="sel" name="init_channel_id" data-init-ch="1">${initRouteChannelOptions(imgProvider)}</select>`)}${`<div data-init-route-extra hidden>${field('上游模型 ID',`<input class="inp mono" name="init_upstream_model" data-init-up="1" data-list="init-route-up-list" autocomplete="off" role="combobox" aria-expanded="false" placeholder="输入或选择上游模型 ID"><datalist id="init-route-up-list"></datalist>`)}</div>`}${`<div data-init-route-extra hidden>${field('权重',`<input class="inp mono" name="init_weight" type="number" min="1" max="100000" value="100">`)}</div>`}</div></div>`:''}
  </form>`,foot:modalFoot()};
};
OV.job=()=>({kind:'modal',title:'新建定时任务',body:`<form class="ov-b pad stack" data-form="jobDo" id="ovf">${field('任务类型','<select class="sel" name="name"><option value="channel_health">渠道探活</option><option value="model_refresh">刷新模型</option><option value="channel_schedule">检查时间表</option><option value="daily_stats">统计汇总</option><option value="log_cleanup">日志清理</option><option value="backup">数据库备份</option></select>')}${field('执行间隔（秒）','<input class="inp" name="every_seconds" type="number" value="300" min="30" required>')}</form>`,foot:modalFoot('创建任务')});
OV.probeSettings=o=>{
  const jobId=o.id&&o.id!=='new'?o.id:'channel_health';
  const task=TASKS.find(t=>t.id===jobId)||TASKS.find(t=>t.kind==='channel_health')||{id:'channel_health',name:'渠道探活',on:true,everySeconds:300};
  const every=task.everySeconds??300;
  const alertDown=D.settings.site?.alert_down??S.sw.alertDown??true;
  const presets=[[60,'1 分钟'],[300,'5 分钟'],[600,'10 分钟'],[1800,'30 分钟'],[3600,'1 小时']];
  return {kind:'modal',title:'渠道探测设置',body:`<form class="ov-b pad stack" data-form="probeSettingsDo" id="ovf">
    <input type="hidden" name="job_id" value="${h(task.id)}">
    <div class="setrow"><div class="t"><b>启用定时探测</b><small>按设定的频率自动测试已启用的渠道连通性并记录健康状态</small></div><input type="checkbox" name="enabled" ${task.on?'checked':''} aria-label="启用定时探测"></div>
    ${field('探测频率（秒）',`<div class="stack" style="gap:8px"><input class="inp mono" name="every_seconds" type="number" min="30" max="31536000" value="${every}" required><div class="tags wrap">${presets.map(([sec,lbl])=>`<button type="button" class="btn sm ghost" data-act="presetEvery" data-v="${sec}">${lbl}</button>`).join('')}</div></div>`,'允许范围 30 – 31536000 秒（最小 30 秒，调度器每 30 秒检查一次）。')}
    <div class="setrow"><div class="t"><b>探测异常/恢复时发送通知</b><small>关闭后仍会执行渠道探测并记录状态，但不再生成站内渠道告警通知</small></div><input type="checkbox" name="alert_down" ${alertDown?'checked':''} aria-label="探测异常/恢复时发送通知"></div>
  </form>`,foot:modalFoot('保存设置')};
};
OV.modelSyncSettings=o=>{
  const jobId=o.id&&o.id!=='new'?o.id:'model_refresh';
  const task=TASKS.find(t=>t.id===jobId)||TASKS.find(t=>t.kind==='model_refresh')||{id:'model_refresh',name:'刷新上游模型',on:true,everySeconds:3600};
  const every=task.everySeconds??3600;
  const prune=Boolean(D.settings.site?.model_refresh_prune??false);
  const disableEmpty=D.settings.site?.model_refresh_disable_empty??true;
  const presets=[[300,'5 分钟'],[600,'10 分钟'],[1800,'30 分钟'],[3600,'1 小时'],[21600,'6 小时'],[86400,'1 天']];
  const busy=S.testing.has(task.id);
  return {kind:'modal',title:'渠道模型定时同步设置',body:`<form class="ov-b pad stack" data-form="modelSyncSettingsDo" id="ovf">
    <input type="hidden" name="job_id" value="${h(task.id)}">
    <div class="setrow"><div class="t"><b>启用定时更新渠道模型</b><small>按设定的间隔拉取已启用渠道的最新上游模型列表并覆盖发现清单</small></div><input type="checkbox" name="enabled" ${task.on?'checked':''} aria-label="启用定时更新渠道模型"></div>
    ${field('更新间隔（秒）',`<div class="stack" style="gap:8px"><input class="inp mono" name="every_seconds" type="number" min="30" max="31536000" value="${every}" required><div class="tags wrap">${presets.map(([sec,lbl])=>`<button type="button" class="btn sm ghost" data-act="presetEvery" data-v="${sec}">${lbl}</button>`).join('')}</div></div>`,'允许范围 30 – 31536000 秒（最小 30 秒，调度器每 30 秒检查一次）。')}
    <div class="setrow"><div class="t"><b>自动剔除渠道已下线模型</b><small>拉取到非空上游模型列表时，自动移除该渠道中已不在上游列表里的已上线路由；拉取失败或返回空列表时跳过不误删。可在渠道「高级设置」单独豁免某渠道。</small></div><input type="checkbox" name="model_refresh_prune" ${prune?'checked':''} aria-label="自动剔除渠道已下线模型"></div>
    <div class="setrow"><div class="t"><b>无可用路由时自动停用公开模型</b><small>当某公开模型的最后一条路由被剔除后，自动停用该公开模型（从 /v1/models 与用户模型列表移除，保留标价与配置）</small></div><input type="checkbox" name="model_refresh_disable_empty" ${disableEmpty?'checked':''} aria-label="无可用路由时自动停用公开模型"></div>
  </form>`,foot:`<button type="button" class="btn" data-act="runModelSyncNow" data-id="${h(task.id)}" ${busy?'disabled':''}>${busyLbl(busy,'立即同步一次','同步中')}</button><span class="sp"></span><button type="button" class="btn" data-act="closeOv">取消</button><button type="submit" class="btn primary" form="ovf">保存设置</button>`};
};
OV.jobEdit=o=>{
  const task=TASKS.find(t=>t.id===o.id);
  if(!task)return {kind:'modal',title:'任务设置',body:'<div class="ov-b pad"><div class="empty">未找到任务</div></div>',foot:'<button class="btn" data-act="closeOv">关闭</button>'};
  const every=task.everySeconds??300;
  const presets=[[60,'1 分钟'],[300,'5 分钟'],[1800,'30 分钟'],[3600,'1 小时'],[86400,'1 天']];
  return {kind:'modal',title:`任务设置 · ${h(task.name)}`,body:`<form class="ov-b pad stack" data-form="jobEditDo" id="ovf">
    <input type="hidden" name="job_id" value="${h(task.id)}">
    <div class="setrow"><div class="t"><b>启用定时执行</b><small>关闭后仅可手动点击「立即运行」</small></div><input type="checkbox" name="enabled" ${task.on?'checked':''} aria-label="启用定时执行"></div>
    ${field('执行间隔（秒）',`<div class="stack" style="gap:8px"><input class="inp mono" name="every_seconds" type="number" min="30" max="31536000" value="${every}" required><div class="tags wrap">${presets.map(([sec,lbl])=>`<button type="button" class="btn sm ghost" data-act="presetEvery" data-v="${sec}">${lbl}</button>`).join('')}</div></div>`,'允许范围 30 – 31536000 秒。')}
  </form>`,foot:modalFoot('保存设置')};
};
async function openResourceOverlay(type,id){
  if(type==='log'){
    const navigation=UI.navigation,account=API.user?.id,previous=S.ov;
    const data=await API.get(logDetailPath(id));
    if(navigation!==UI.navigation||account!==API.user?.id||previous!==S.ov)return;
    const item=D.log(data.item,data.attempts),index=LOGS.findIndex(l=>l.id===id);
    if(index>=0)LOGS[index]=item;else LOGS.push(item);
  }
  if(type==='model')S.modelSeedName='';
  if(type==='channel')S.manualModel='';
  openOv(type,id||'new');
  if(type==='model'){syncModelPrices($('#ovf'));syncFreeConfirm($('#ovf'));}
}
function syncBaselineKeyEnabled(keyId,enabled){
  if(!S.draftBaseline)return;
  try{
    const snap=JSON.parse(S.draftBaseline);
    if(Array.isArray(snap.keys)){
      for(const k of snap.keys)if(k.id===keyId)k.enabled=enabled;
      S.draftBaseline=JSON.stringify(snap);
    }
  }catch(_){}
}
function syncBaselineAvail(avail){
  if(!S.draftBaseline)return;
  try{
    const snap=JSON.parse(S.draftBaseline);
    snap.avail=[...avail];
    S.draftBaseline=JSON.stringify(snap);
  }catch(_){}
}
async function refreshAfterOffboard(channelId,res,returnTo){
  if(S.routeEditModel&&res?.affected_models?.includes(S.routeEditModel)){
    S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;
  }
  if(res?.channel){
    const idx=D.raw.channels.findIndex(c=>c.id===channelId);
    if(idx>=0)D.raw.channels[idx]=res.channel;
  }
  if(Array.isArray(res?.items)&&res.items.length){
    for(const item of res.items){
      const idx=D.raw.models.findIndex(m=>m.name===item.name);
      if(idx>=0)D.raw.models[idx]=item;
    }
  }else if(Array.isArray(res?.affected_models)&&res.affected_models.length){
    const removedUps=new Set(res.removed_upstream_models||[]);
    const disabled=new Set(res.disabled_models||[]);
    for(const name of res.affected_models){
      const m=D.raw.models.find(x=>x.name===name);
      if(!m)continue;
      if(removedUps.size&&Array.isArray(m.routes)){
        m.routes=m.routes.map(tier=>tier.filter(r=>!(r.channel_id===channelId&&removedUps.has(r.upstream_model)))).filter(tier=>tier.length);
      }
      if(disabled.has(name))m.enabled=false;
    }
  }
  D.rebuild();
  render();
  if(returnTo?.type==='channel'&&S.draft?.id===channelId){
    const updated=chan(channelId);
    if(updated)S.draft.raw=updated.raw;
    S.ov=returnTo;
    renderOverlay();
  }else if(returnTo?.type==='onboard'&&S.onboard?.channelId===channelId){
    await openOnboardModal(channelId);
  }else{
    closeOv();
  }
}
function channelNetworkChanged(d,payload){
  if(!d?.raw)return true;
  const savedUrl=(d.raw.base_url||'').trim().replace(/\/+$/,'');
  const draftUrl=(payload.base_url||'').trim().replace(/\/+$/,'');
  const savedProxy=d.raw.proxy_id||null;
  const draftProxy=payload.proxy_id||null;
  const savedClient=d.raw.config?.upstream_client||null;
  const draftClient=payload.config?.upstream_client||null;
  return draftUrl!==savedUrl||payload.protocol!==d.raw.protocol||draftProxy!==savedProxy||draftClient!==savedClient;
}
function channelPayload(d){
  return {name:d.name.trim(),protocol:d.proto,base_url:d.url.trim(),enabled:d.enabled??true,proxy_id:d.proxy||null,keys:d.keys.filter(k=>k.secret).map(k=>k.secret),config:{
    category:d.cat.trim()||'其他',tags:d.tagText.split(/[,，]/).map(x=>x.trim()).filter(Boolean),note:d.note||'',concurrency:num(d.concurrency,'并发',1,1000),load_factor:num(d.load,'负载因子',1,100),max_sessions:num(d.maxSessions,'会话数',0,100000),cost_rate_ppm:micros(d.mult,'渠道成本倍率'),window_limit_micros:micros(d.windowLimit||'0'),daily_limit_micros:micros(d.dailyLimit||'0'),rpm_limit:num(d.rpmLimit||0,'RPM'),guard:d.guardSel==='inherit'?null:d.guardSel==='on',limit_guard:d.limitSel==='inherit'?null:d.limitSel==='on',auto_prune_models:!d.autoPruneSel||d.autoPruneSel==='inherit'?null:d.autoPruneSel==='on',
    ttfb_seconds:d.ttfbTimeout===''?null:num(d.ttfbTimeout,'首字超时',1,3600),total_seconds:d.totalTimeout===''?null:num(d.totalTimeout,'总超时',1,3600),idle_seconds:d.raw?.config?.idle_seconds??null,client_lock:d.clientLock||null,upstream_client:d.upstreamClient||null,
    schedule:{enabled:String(d.sched.on)==='true',from:d.sched.from,to:d.sched.to,days:d.sched.days,timezone:d.sched.timezone||D.settings.site?.timezone||'Asia/Shanghai'},available_models:[...d.avail]}};
}
async function applyChannelAction(action,ids){
  const done=new Set(),dialog=S.ov;
  try{
    for(const id of ids){
      const path=pathId('channels',id);
      if(action==='del')await API.delete(path);
      else if(action==='test')await API.post(path+'/test');
      else await API.patch(path,{enabled:action==='on'});
      done.add(id);
    }
  }finally{
    S.chSel=S.chSel.filter(id=>!done.has(id));
    if(action==='del'&&done.size){
      if(S.routeEdit)S.routeEdit=S.routeEdit.flatMap(tier=>{
        const remaining=tier.filter(r=>!done.has(r.channel_id));
        return remaining.length||!tier.length?[remaining]:[];
      });
      if(S.ov===dialog||(S.ov?.type==='channel'&&done.has(S.ov.id)))closeOv();
    }
    await redrawData();
  }
  toast(action==='del'?'渠道已删除':'批量操作完成');
}
function confirmChannelDelete(ids,fromSelection=false){
  if(!ids.length)return;
  const names=ids.map(id=>`「${chan(id).name}」`).join('、');
  const target=ids.length===1?names:`所选 ${ids.length} 个渠道（${names}）`;
  const returnTo=S.ov?.type==='channel'?S.ov:null;
  confirmAction('删除渠道',`确定删除${target}？删除后将停止接收新请求，撤销所属上游密钥，并解除这些渠道与模型的路由关联。公开模型、历史调用记录和账务记录保留。`,async()=>{
    if(fromSelection){
      const current=new Set(selectedChannelIds());
      if(current.size!==ids.length||ids.some(id=>!current.has(id))){
        closeOv();drawBatch();throw new Error('渠道选择已变化，请重新选择后确认删除');
      }
    }
    await applyChannelAction('del',ids);
  },{yes:'删除',returnTo});
}
Object.assign(FORM,{
  async userDo(f){const id=S.ov.id,input={name:val(f,'name').trim(),email:val(f,'email').trim(),role:val(f,'role'),concurrency:num(val(f,'concurrency'),'并发',1,1000)};if(val(f,'password'))input.password=val(f,'password');await mutation('用户已保存',()=>id==='new'?API.post('/api/users',input):API.patch(pathId('users',id),input));},
  async keyDo(f){const days=Number(val(f,'exp')),customKey=val(f,'custom_key').trim(),picked=[...f.querySelectorAll('input[name="model_pick"]:checked')].map(el=>el.value),rawModels=val(f,'models').split(/[,，、\s]+/).filter(Boolean),patterns=picked.length?picked:(rawModels.length?rawModels:['*']),input={name:val(f,'name').trim(),user_id:val(f,'user_id')||ME,quota_micros:val(f,'limit').trim()===''?null:micros(val(f,'limit')),rpm:num(val(f,'rpm'),'RPM',1,100000),concurrency:num(val(f,'conc')||0,'并发',0,1000),model_patterns:patterns,allowed_ips:val(f,'ip').split(/[,，\s]+/).filter(Boolean),expires_at:days?new Date(Date.now()+days*86400000).toISOString():null};if(customKey){if(!/^[\x21-\x7e]+$/.test(customKey))throw new Error('自定义密钥仅支持不含空格的可打印 ASCII 字符');input.custom_key=customKey;}const result=await API.post('/api/keys',input);await redrawData();S.ov={type:'keyDone',key:result.token,name:result.item.name};renderOverlay(true);},
  async keyEditDo(f){const id=S.ov.id,customKey=val(f,'custom_key').trim(),picked=[...f.querySelectorAll('input[name="model_pick"]:checked')].map(el=>el.value),input={name:val(f,'name').trim(),quota_micros:val(f,'limit').trim()===''?null:micros(val(f,'limit')),rpm:num(val(f,'rpm'),'RPM',1,100000),concurrency:num(val(f,'conc')||0,'并发',0,1000),model_patterns:picked.length?picked:['*'],allowed_ips:val(f,'ip').split(/[,，\s]+/).filter(Boolean)};if(customKey){if(!/^[\x21-\x7e]+$/.test(customKey))throw new Error('自定义密钥仅支持不含空格的可打印 ASCII 字符');input.custom_key=customKey;}await mutation('密钥已保存',()=>API.patch(pathId('keys',id),input));},
  async modelDo(f){
    const id=S.ov.id,model=MODELS.find(m=>m.name===id),upClient=val(f,'upstream_client').trim()||null;
    const image=readImagePricing(f);
    const input={
      name:val(f,'name').trim(),
      group_id:val(f,'group_id')||null,
      enabled:val(f,'enabled')==='true',
      prices:image?{input:0,output:0,cache_read:0,cache_write:0}:Object.fromEntries(['input','output','cache_read','cache_write'].map(k=>[k,micros(val(f,k),'模型价格')])),
      capabilities:image?['image_generation']:new FormData(f).getAll('capability'),
      routes:model?.raw.routes||[],
      config:{
        vendor:val(f,'vendor')||'other',
        description:val(f,'description'),
        concurrency:num(val(f,'concurrency'),'模型并发',1),
        context_window:image?(model?.raw.config?.context_window||128000):num(val(f,'context_window'),'上下文',1,16000000),
        max_output_tokens:image?(model?.raw.config?.max_output_tokens||4096):num(val(f,'max_output_tokens'),'输出上限',1,16000000),
        image_generation:image,
      },
    };
    if(image){
      if((simpleImageConfig(image)?!image.price_micros||image.edit_price_micros===0:image.variants.some(v=>!v.price_micros||image.editing&&v.edit_price_micros===0))&&!f.elements.namedItem('free_ok')?.checked){
        throw new Error('图片规格含零价，请填写每张标价或确认免费提供');
      }
    }else{
      const defOut=val(f,'default_output_tokens').trim();
      if(defOut!=='')input.config.default_output_tokens=num(defOut,'默认输出',1,input.config.max_output_tokens);
      else if(model?.raw.config?.default_output_tokens!=null)input.config.default_output_tokens=null;
      if(!input.prices.input&&!input.prices.output&&!f.elements.namedItem('free_ok')?.checked){
        throw new Error('输入、输出标价均为 0，调用将不计费。请填写标价（美元 / 百万 token）；免费模型请勾选「确认零价规格或零价模型免费提供」后再保存');
      }
    }
    if(upClient)input.config.upstream_client=upClient;
    else if(model?.raw.config?.upstream_client)input.config.upstream_client=null;
    const initChId=id==='new'?val(f,'init_channel_id').trim():'';
    if(initChId){
      const ch=chan(initChId);
      if(!ch)throw new Error('所选初始渠道不存在');
      if(image&&ch.proto!==image.provider)throw new Error(`生图模型不能绑定 ${PROTO[ch.proto]||ch.proto} 渠道，请选择 ${PROTO[image.provider]||image.provider} 渠道`);
      const initUp=upstreamId(ch.proto,val(f,'init_upstream_model').trim()||input.name);
      if(!initUp)throw new Error('初始路由的上游模型名不能为空');
      const initWeight=num(val(f,'init_weight')||'100','初始路由权重',1,100000);
      input.routes=[[{channel_id:initChId,upstream_model:initUp,weight:initWeight}]];
    }
    const keepDirtyRoute=id!=='new'&&S.routeDirty&&S.routeEditModel===id;
    S.modelSeedName='';
    if(!keepDirtyRoute){S.model=input.name;S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;}
    const msg=initChId?'模型与初始路由已保存':keepDirtyRoute?'模型已保存（下方未保存的路由修改已保留）':'模型已保存，可在下方路由编辑器配置渠道与权重';
    await mutation(msg,()=>id==='new'?API.post('/api/models',input):API.patch(pathId('models',id),input));
  },
  async topupDo(f){const amount=micros(val(f,'amt'),'调账金额',true);if(!amount)throw new Error('调账金额不能为 0');const body={user_id:S.ov.id,amount_micros:amount,note:val(f,'note').trim(),operation_id:S.ov.operationId||(S.ov.operationId=newUuid())};await mutation('账本已记录此次调账',()=>API.post('/api/wallet/adjust',body));},
  async codeDo(f){await mutation('兑换码已生成',()=>API.post('/api/codes',{amount_micros:micros(val(f,'amt')),count:num(val(f,'n'),'数量',1,20),expires_days:num(val(f,'exp'),'有效期',1,3650)}));},
  async redeem(f){try{await API.post('/api/wallet/redeem',{code:val(f,'code').trim()});S.redeemErr='';await redrawData();toast('兑换成功，余额已更新');}catch(e){S.redeemErr=ferror(e);render();}},
  async proxyDo(f){const id=S.ov.id,body={name:val(f,'name').trim(),kind:val(f,'type'),host:val(f,'host').trim(),port:num(val(f,'port'),'端口',1,65535),username:val(f,'user'),note:val(f,'note')};if(id==='new'||val(f,'pass'))body.password=val(f,'pass');await mutation('代理已保存',()=>id==='new'?API.post('/api/proxies',body):API.patch(pathId('proxies',id),body));},
  async groupDo(f){const existing=GROUPS.find(g=>g.name===S.ov.id),body={name:val(f,'name').trim(),rate_ppm:micros(val(f,'rate'),'倍率'),note:val(f,'note'),models:new FormData(f).getAll('m')};await mutation('分组已保存，新的倍率用于之后的请求',()=>existing?API.patch(pathId('groups',existing.id),body):API.post('/api/groups',body));},
  async annDo(f){const id=S.ov.id,toVal=val(f,'to'),body={title:val(f,'title').trim(),body:val(f,'body'),level:val(f,'level'),audience:(toVal==='admin'||toVal==='仅管理员')?'admin':'all',pinned:val(f,'pinned')==='yes',enabled:val(f,'enabled')!=='false'};await mutation('公告已发布',()=>API.post(id&&id!=='new'?pathId('announcements',id):'/api/announcements',body));},
  async jobDo(f){await mutation('任务已创建',()=>API.post('/api/jobs',{name:val(f,'name'),every_seconds:num(val(f,'every_seconds'),'执行间隔',30,31536000),config:{}}));},
  async jobEditDo(f){
    const id=val(f,'job_id');
    const every=num(val(f,'every_seconds'),'执行间隔',30,31536000);
    const enabled=Boolean(f.elements.namedItem('enabled')?.checked);
    await mutation('任务设置已保存',()=>API.patch(pathId('jobs',id),{enabled,every_seconds:every}));
  },
  async probeSettingsDo(f){
    const id=val(f,'job_id')||'channel_health';
    const every=num(val(f,'every_seconds'),'探测频率',30,31536000);
    const enabled=Boolean(f.elements.namedItem('enabled')?.checked);
    const alertDown=Boolean(f.elements.namedItem('alert_down')?.checked);
    await mutation('渠道探测设置已保存',async()=>{
      await API.patch(pathId('jobs',id),{enabled,every_seconds:every});
      await saveSetting('site',{alert_down:alertDown});
    });
  },
  async modelSyncSettingsDo(f){
    const id=val(f,'job_id')||'model_refresh';
    const every=num(val(f,'every_seconds'),'更新间隔',30,31536000);
    const enabled=Boolean(f.elements.namedItem('enabled')?.checked);
    const prune=Boolean(f.elements.namedItem('model_refresh_prune')?.checked);
    const disableEmpty=Boolean(f.elements.namedItem('model_refresh_disable_empty')?.checked);
    await mutation('渠道模型同步设置已保存',async()=>{
      await API.patch(pathId('jobs',id),{enabled,every_seconds:every});
      await saveSetting('site',{model_refresh_prune:prune,model_refresh_disable_empty:disableEmpty});
    });
  },
});
Object.assign(ACT,{
  async toggleUser(el){const u=USERS.find(u=>u.id===el.dataset.id);await mutation('用户状态已更新',()=>API.patch(pathId('users',u.id),{enabled:!u.on}),{close:false});},
  async toggleKey(el){const k=KEYS.find(k=>k.id===el.dataset.id);await mutation('密钥状态已更新',()=>API.patch(pathId('keys',k.id),{enabled:!k.on}),{close:false});},
  async copyKey(el){
    const id=el?.dataset?.id;
    if(!id)throw new Error('未找到密钥');
    const result=await API.post(pathId('keys',id)+'/secret');
    if(!result?.token)throw new Error('未能获取密钥');
    const name=KEYS.find(k=>k.id===id)?.name||'密钥';
    copyText(result.token,()=>{
      S.ov={type:'keyDone',key:result.token,name};
      renderOverlay(true);
      toast('浏览器阻止自动复制，请在弹窗中复制密钥','warning');
    });
  },
  keyModelsToggle(el){
    const box=el.closest('[data-msel="keyModels"]');if(!box)return;
    const drop=box.querySelector('.msel-drop');if(!drop)return;
    const open=drop.hidden;
    drop.hidden=!open;
    el.setAttribute('aria-expanded',String(open));
    if(open)drop.querySelector('[data-key-mq]')?.focus();
  },
  keyModelsClear(el){
    const box=el.closest('[data-msel="keyModels"]');if(!box)return;
    box.querySelectorAll('input[name="model_pick"]').forEach(c=>{c.checked=false;});
    syncKeyModelPicker(box);
  },
  keyModelRm(el){
    const box=el.closest('[data-msel="keyModels"]'),name=el.dataset.v;if(!box||!name)return;
    box.querySelectorAll('input[name="model_pick"]').forEach(c=>{if(c.value===name)c.checked=false;});
    syncKeyModelPicker(box);
  },
  resetKey(el){const k=KEYS.find(k=>k.id===el.dataset.id);confirmAction('重置密钥',`旧密钥将立即失效。确认重置「${k.name}」？`,async()=>{const result=await API.post(pathId('keys',k.id)+'/reset');await redrawData();S.ov={type:'keyDone',key:result.token,name:k.name};renderOverlay(true);});},
  askRevoke(el){const k=KEYS.find(k=>k.id===el.dataset.id);confirmAction('撤销密钥',`撤销「${k.name}」后不可恢复。`,()=>mutation('密钥已撤销',()=>API.delete(pathId('keys',k.id))));},
  askVoid(el){const c=CODES.find(c=>c.code===el.dataset.id);confirmAction('作废兑换码','作废后此兑换码不能再使用。',()=>mutation('兑换码已作废',()=>API.delete(pathId('codes',c.id))));},
  async toggleCh(el){const c=chan(el.dataset.id);await mutation('渠道状态已更新',()=>API.patch(pathId('channels',c.id),{enabled:!c.enabled}),{close:false});},
  chDel(el){if(chan(el.dataset.id))confirmChannelDelete([el.dataset.id]);},
  chTab(el){
    if(S.ov?.type!=='channel')return;
    const next=el?.dataset?.tab==='advanced'?'advanced':'basic';
    S.ov.tab=next;
    renderOverlay();
    const body=$('#overlay .ov-b');if(body)body.scrollTop=0;
    $(`#overlay #ch-tab-${next}`)?.focus({preventScroll:true});
  },
  openChAdvanced(){
    ACT.chTab({dataset:{tab:'advanced'}});
  },
  async setChKeyEnabled(el){
    const {id,keyId,enabled}=el.dataset,draft=S.draft;
    if(S.ov?.type!=='channel'||!draft?.id||draft.id!==id||!draft.keys.some(k=>k.id===keyId))return;
    await mutation(enabled==='true'?'上游密钥已启用':'上游密钥已停用',
      ()=>API.patch(pathId('channels',id)+'/keys/'+encodeURIComponent(keyId),{enabled:enabled==='true'}),{close:false});
    syncBaselineKeyEnabled(keyId,enabled==='true');
  },
  gotoModel(el){
    const name=el.dataset.id;
    if(!name)return;
    const go=()=>{
      S.model=name;S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;
      closeOv();
      if(S.role==='admin'&&S.page==='models')render();
      else location.hash='#/admin/models';
    };
    if(isChannelDraftDirty()){
      confirmAction('放弃未保存的渠道修改？',`跳转查看模型「${name}」将关闭渠道抽屉并丢弃未保存的改动。`,go,{yes:'放弃并跳转',returnTo:S.ov});
      return;
    }
    go();
  },
  addKey(){const d=S.draft,keys=(d.newKey||'').split(/[,，\s]+/).filter(Boolean);if(!keys.length)throw new Error('请输入上游密钥');for(const secret of keys){if(secret.length<8)throw new Error('上游密钥至少 8 个字符');if(!d.keys.some(k=>k.secret===secret))d.keys.push({secret,tail:secret.slice(-4),enabled:true});}d.newKey='';renderOverlay();},
  rmKey(el){S.draft.keys.splice(+el.dataset.i,1);renderOverlay();},
  manualModel(){const value=upstreamId(S.draft.proto,S.manualModel||'');if(!value)throw new Error('请输入模型名');if(!S.draft.avail.includes(value))S.draft.avail.push(value);S.manualModel='';renderOverlay();},
  rmAvailModel(el){
    const d=S.draft,value=el.dataset.v;
    if(!d||!value)return;
    d.avail=d.avail.filter(m=>m!==value);
    d.fresh=(d.fresh||[]).filter(m=>m!==value);
    renderOverlay();
  },
  async fetchModels(){
    const d=S.draft,payload=channelPayload(d);
    d.fetching=true;renderOverlay();
    try{
      let names,isDraftProbe=false,serverItem=null;
      if(d.id&&!payload.keys.length){
        if(channelNetworkChanged(d,payload)){
          isDraftProbe=true;
          names=(await API.post('/api/channels/discover',{...payload,channel_id:d.id})).items;
        }else{
          const r=await API.post(pathId('channels',d.id)+'/models');
          names=r.discovered_models;
          serverItem=r.item||null;
        }
      }else{
        isDraftProbe=true;
        names=(await API.post('/api/channels/discover',d.id?{...payload,channel_id:d.id}:payload)).items;
      }
      const prevAvail=[...(d.avail||[])];
      const nextAvail=[...new Set(names||[])];
      const nextSet=new Set(nextAvail);
      const removedCount=prevAvail.filter(n=>!nextSet.has(n)).length;
      d.fresh=nextAvail.filter(n=>!prevAvail.includes(n));
      d.avail=nextAvail;
      if(!isDraftProbe&&d.id){
        if(serverItem){
          d.raw=serverItem;
          const idx=D.raw.channels.findIndex(c=>c.id===d.id);
          if(idx>=0)D.raw.channels[idx]=serverItem;
          D.rebuild();
          if(S.page==='channels')render();
        }else if(d.raw){
          d.raw.config={...(d.raw.config||{}),available_models:[...nextAvail]};
        }
        syncBaselineAvail(nextAvail);
      }
      const missingBound=d.id?[...new Set(chRoutes(d.id).map(r=>r.upstream_model))].filter(up=>!nextSet.has(up)).length:0;
      const diffParts=[];
      if(d.fresh.length)diffParts.push(`新增 ${d.fresh.length}`);
      if(removedCount)diffParts.push(`移除 ${removedCount} 个已下线`);
      const diffText=diffParts.length?`（${diffParts.join('，')}）`:'';
      const missingText=missingBound?`；另有 ${missingBound} 个已上线模型不在最新列表`:'';
      toast(isDraftProbe?`已从草稿配置读取 ${nextAvail.length} 个模型${diffText}（尚未保存）${missingText}`:`已从上游读取 ${nextAvail.length} 个模型${diffText}${missingText}`);
    }finally{d.fetching=false;renderOverlay();}
  },
  offboardModel(el){
    const channelId=el.dataset.id,up=el.dataset.up;
    const c=chan(channelId);
    if(!c||!up)return;
    const routes=chRoutes(channelId).filter(r=>r.upstream_model===up);
    const affected=[...new Set(routes.map(r=>r.model))];
    if(!affected.length){toast('该模型未在当前渠道绑定路由','warning');return;}
    const willDisable=affected.filter(name=>{
      const m=MODELS.find(x=>x.name===name);
      if(!m||!m.enabled)return false;
      return !m.routes.flat().some(r=>!(r.channel_id===channelId&&r.upstream_model===up));
    });
    const returnTo=S.ov;
    const disableHint=willDisable.length?` 其中 ${willDisable.map(n=>`「${n}」`).join('、')} 移除后无其他可用渠道，将自动停用（保留标价与配置）。`:'';
    confirmAction(
      '下线渠道模型',
      `确定从渠道「${c.name}」移除上游模型「${up}」的路由？涉及公开模型：${affected.map(n=>`「${n}」`).join('、')}。${disableHint}`,
      async()=>{
        const res=await API.post(pathId('channels',channelId)+'/offboard',{upstream_models:[up],disable_empty_models:true});
        await refreshAfterOffboard(channelId,res,returnTo);
        toast(`已下线「${up}」：移除 ${res.removed_routes} 条路由${res.disabled_models?.length?`，停用 ${res.disabled_models.length} 个无路由模型`:''}`);
      },
      {yes:'确认下线',returnTo}
    );
  },
  pruneChannelOffline(el){
    const channelId=el.dataset.id;
    const c=chan(channelId);
    if(!c)return;
    const availSource=S.draft?.id===channelId?S.draft.avail:c.avail;
    const availSet=new Set(availSource||[]);
    const missing=[...new Set(chRoutes(channelId).map(r=>r.upstream_model).filter(up=>!availSet.has(up)))];
    if(!missing.length){toast('当前渠道没有需要清理的已下线路由');return;}
    const affected=[...new Set(chRoutes(channelId).filter(r=>!availSet.has(r.upstream_model)).map(r=>r.model))];
    const willDisable=affected.filter(name=>{
      const m=MODELS.find(x=>x.name===name);
      if(!m||!m.enabled)return false;
      return !m.routes.flat().some(r=>!(r.channel_id===channelId&&!availSet.has(r.upstream_model)));
    });
    const returnTo=S.ov;
    const disableHint=willDisable.length?` 其中 ${willDisable.length} 个公开模型将无其他可用路由并自动停用（保留标价与配置）。`:'';
    confirmAction(
      '一键清理已下线模型',
      `确定从渠道「${c.name}」剔除 ${missing.length} 个不在当前上游列表中的模型路由（涉及 ${affected.length} 个公开模型）？${disableHint}`,
      async()=>{
        const res=await API.post(pathId('channels',channelId)+'/offboard',{upstream_models:missing,disable_empty_models:true});
        await refreshAfterOffboard(channelId,res,returnTo);
        toast(`已清理 ${res.removed_routes} 条已下线路由${res.disabled_models?.length?`，停用 ${res.disabled_models.length} 个无路由模型`:''}`);
      },
      {yes:'确认清理',returnTo}
    );
  },
  async runModelSyncNow(el){
    const id=el.dataset.id||'model_refresh';
    S.testing.add(id);renderOverlay();
    try{
      const result=await API.post(pathId('jobs',id)+'/run');
      await redrawData();
      if(result.item?.status==='failed')throw new Error(result.item.result||'模型同步失败');
      toast(result.item?.result||'模型同步已完成');
    }finally{S.testing.delete(id);renderOverlay();}
  },
  async testDraft(){
    const d=S.draft,payload=channelPayload(d);
    d.testing=true;renderOverlay();
    try{
      if(d.id&&!payload.keys.length){
        if(channelNetworkChanged(d,payload)){
          await API.post('/api/channels/discover',{...payload,channel_id:d.id});
          toast('草稿连接测试成功（尚未保存）');
        }else{
          await API.post(pathId('channels',d.id)+'/test');
          toast('模型列表接口连接成功；可到调试台验证具体模型推理');
        }
      }else{
        await API.post('/api/channels/discover',d.id?{...payload,channel_id:d.id}:payload);
        toast(d.id?'草稿连接测试成功（尚未保存）':'模型列表接口连接成功；可到调试台验证具体模型推理');
      }
    }finally{d.testing=false;renderOverlay();}
  },
  async saveCh(closeAfter=true){const d=S.draft,missing=draftTodo(d);if(missing)throw new Error(missing);const payload=channelPayload(d),removed=d.id?(d.raw.keys||[]).filter(k=>!d.keys.some(x=>x.id===k.id)):[];return await mutation('渠道已保存',async()=>{const response=d.id?await API.patch(pathId('channels',d.id),payload):await API.post('/api/channels',payload);for(const k of removed)await API.delete(pathId('channels',d.id)+'/keys/'+k.id);return response;},{close:closeAfter});},
  async saveChOnboard(){const res=await ACT.saveCh(false);const id=res?.item?.id||S.draft?.id;if(id)openOnboardModal(id);},
  async copyCh(el){const c=chan(el.dataset.id);await mutation('渠道已复制，默认停用',()=>API.post(pathId('channels',c.id)+'/copy',{name:c.name+' · 副本'}),{close:false});},
  async test(el){const id=el.dataset.id;S.testing.add(id);render();try{await API.post(pathId('channels',id)+'/test');toast('模型列表接口测试通过；未发送推理请求');}finally{S.testing.delete(id);await redrawData();}},
  async testAll(){for(const c of CHANNELS){try{await API.post(pathId('channels',c.id)+'/test');}catch(error){toast(`${c.name}：${ferror(error)}`,'warning');}}await redrawData();},
  async refreshBal(el){if(!el.dataset.id)throw new Error('当前渠道没有标准余额查询接口；页面不会生成模拟余额');await API.post(pathId('channels',el.dataset.id)+'/balance');await redrawData();},
  chSel(el){const id=el.dataset.id;S.chSel=el.checked?[...new Set([...S.chSel,id])]:S.chSel.filter(x=>x!==id);drawBatch();},
  chSelAll(el){S.chSel=el.checked?chRows().map(c=>c.id):[];drawBatch();},
  async chBatch(el){
    const action=el.dataset.v;
    if(action==='none'){S.chSel=[];drawBatch();return;}
    const ids=selectedChannelIds();
    if(!ids.length){drawBatch();return;}
    if(action==='del')confirmChannelDelete(ids,true);
    else if(['on','off','test'].includes(action))await applyChannelAction(action,ids);
  },
  groupDel(el){const g=GROUPS.find(g=>g.name===el.dataset.id);confirmAction('删除定价分组',`删除「${g.name}」后，其中模型回到default ×1。`,()=>mutation('分组已删除',()=>API.delete(pathId('groups',g.id))));},
});

function guardConfig(f){const prev=D.raw.rules.find(r=>r.id===S.ov?.id)?.config;return {...(prev?.preset?{preset:true}:{}),mode:val(f,'mode'),pattern:val(f,'words').trim(),action:val(f,'action'),scope:new FormData(f).getAll('ch')};}
function errorConfig(f){return {mode:({status:'status',keyword:'keyword',regex:'regex','状态码':'status','关键词':'keyword','正则':'regex'})[val(f,'kind')]||'status',pattern:val(f,'match').trim(),reply:val(f,'reply'),keep_id:val(f,'keepId')==='yes'};}
async function saveRule(f,category){const id=S.ov.id,body={category,name:val(f,'name').trim(),enabled:D.raw.rules.find(r=>r.id===id)?.enabled??true,config:category==='guard'?guardConfig(f):errorConfig(f)};await mutation('规则已保存',()=>API.post(id==='new'?'/api/rules':pathId('rules',id),body));}
async function toggleRule(id){const r=D.raw.rules.find(r=>r.id===id);await mutation('规则状态已更新',()=>API.post(pathId('rules',id),{category:r.category,name:r.name,enabled:!r.enabled,config:r.config}),{close:false});}
async function channelOverride(id,field,value){await mutation('渠道策略已更新',()=>API.patch(pathId('channels',id),{config:{[field]:value}}),{close:false});}
async function persistLook(){
  if(lookUser())await savePreference({background:{...S.bgU}});
  else{const {custom,...config}=S.bg;await saveSetting('appearance',{...config,custom:custom.filter(a=>a.external)});}
  applyBg();
}
Object.assign(FORM,{ruleDo:f=>saveRule(f,'guard'),errDo:f=>saveRule(f,'error')});
Object.assign(ACT,{
  async pxToggle(el){const p=proxyOf(el.dataset.id);await mutation('代理状态已更新',()=>API.patch(pathId('proxies',p.id),{enabled:!p.on}),{close:false});},
  async pxTest(el){const id=el.dataset.id;S.testing.add(id);render();try{const result=await API.post(pathId('proxies',id)+'/test');if(!result.item.ok)throw new Error(`代理测试失败：${result.item.error_code||result.item.status_code}`);toast(`代理连接耗时 ${result.item.latency_ms} ms`);}finally{S.testing.delete(id);await redrawData();}},
  async pxTestAll(){for(const p of PROXIES){const r=await API.post(pathId('proxies',p.id)+'/test');if(!r.item.ok)toast(`${p.name} 测试失败`,'warning');}await redrawData();},
  pxDel(el){const p=proxyOf(el.dataset.id),count=proxyUse(p.id);confirmAction('删除代理',count?`有 ${count} 个渠道使用「${p.name}」。删除会解绑这些渠道，之后改为直连。`:`删除「${p.name}」？`,()=>mutation('代理已删除',()=>API.delete(pathId('proxies',p.id)+'?detach=true')));},
  async taskToggle(el){const t=TASKS.find(t=>t.id===el.dataset.id);await mutation('任务状态已更新',()=>API.patch(pathId('jobs',t.id),{enabled:!t.on}),{close:false});},
  async taskRun(el){const id=el.dataset.id;S.testing.add(id);render();try{const result=await API.post(pathId('jobs',id)+'/run');if(result.item?.status==='failed')throw new Error(result.item.result||'任务执行失败');toast(result.item?.result||'任务已执行');}finally{S.testing.delete(id);await redrawData();}},
  presetEvery(el){
    const form=el.closest('form'),input=form?.elements?.namedItem('every_seconds');
    if(input){input.value=el.dataset.v;input.focus();}
  },
  async saveDefaultModelCaps(el){
    const form=el.closest('form');if(!form)return;
    const caps=new FormData(form).getAll('capability');
    await saveSetting('site',{default_model_capabilities:caps});
    toast(caps.length?`已设为新建默认能力（${caps.length} 项）`:'已将新建默认能力设为空');
  },
  async annPin(el){const a=D.raw.announcements.find(a=>a.id===el.dataset.id);await mutation(a.pinned?'已取消置顶':'公告已置顶',()=>API.post(pathId('announcements',a.id),{title:a.title,body:a.body,level:a.level,audience:a.audience,pinned:!a.pinned,enabled:a.enabled}),{close:false});},
  annDel(el){confirmAction('删除公告','删除后用户将看不到这条公告。',()=>mutation('公告已删除',()=>API.delete(pathId('announcements',el.dataset.id))));},
  async hideBanner(){S.hideBanner=true;await savePreference({hide_banner:true});render();},
  async guardToggle(){await saveSetting('guard',{enabled:!GUARD.on});render();},
  async guardSet(el){await saveSetting('guard',{[el.dataset.k]:el.dataset.v});render();},
  async guardNotify(){await saveSetting('guard',{notify:!GUARD.notify});render();},
  async wlRm(el){await saveSetting('guard',{whitelist:GUARD.whitelist.filter(id=>id!==el.dataset.id)});render();},
  ruleToggle:el=>toggleRule(el.dataset.id),errRuleToggle:el=>toggleRule(el.dataset.id),
  async ruleBlockAll(){
    const targets=D.raw.rules.filter(r=>r.category==='guard'&&r.enabled&&r.config?.action!=='block');
    if(!targets.length){toast('所有已启用规则均已是拦截状态');return;}
    await mutation(`已将 ${targets.length} 条规则设为直接拦截`,async()=>{
      for(const r of targets){
        await API.post(pathId('rules',r.id),{category:'guard',name:r.name,enabled:true,config:{...r.config,action:'block'}});
      }
    },{close:false});
  },
  toggleGuard:el=>channelOverride(el.dataset.id,'guard',!guardOn(chan(el.dataset.id))),guardReset:el=>channelOverride(el.dataset.id,'guard',null),
  async ruleTest(){const form=$('#ovf'),result=await API.post('/api/rules/test',{category:'guard',config:guardConfig(form),sample:val(form,'sample')});$('#rule-test').textContent=result.matched?'命中此规则':'没有命中此规则';},
  ruleDel(el){confirmAction('删除规则','删除后此规则不再生效。',()=>mutation('规则已删除',()=>API.delete(pathId('rules',el.dataset.id))));},
  errDel(el){ACT.ruleDel(el);},
  async limitToggle(){await saveSetting('limits',{enabled:!LIMITG.on});render();},
  async limitSet(el){await saveSetting('limits',{[el.dataset.k==='onHit'?'on_hit':el.dataset.k]:el.dataset.v});render();},
  async limitItem(el){const key=el.dataset.k;await saveSetting('limits',{[key==='conc'?'concurrency':key]:!LIMITG.items[key]});render();},
  toggleLimit:el=>channelOverride(el.dataset.id,'limit_guard',!limitOn(chan(el.dataset.id))),limitReset:el=>channelOverride(el.dataset.id,'limit_guard',null),
  async errSw(el){const k=el.dataset.k;if(k==='hideUrl'){await saveSetting('errors',{hide_url:!ERRMSG.hideUrl});render();return;}await saveSetting('errors',{[k==='on'?'enabled':'keep_raw']:!ERRMSG[k]});render();},
  async errTest(){S.errCode=$('#err-code').value;S.errSample=$('#err-sample').value;const result=await API.post('/api/errors/test',{status:num(S.errCode,'HTTP 状态码',100,599),sample:S.errSample});S.errorPreview=result;render();},
  async sw(el){const key=el.dataset.k;if(key==='walletMail'){await savePreference({wallet_mail:!S.sw.walletMail});S.sw.walletMail=!S.sw.walletMail;toast('提醒偏好已保存，邮件服务配置后生效');}else{const map={register:['site','registration'],body:['site','log_bodies'],logIp:['site','log_ip'],geo:['site','geo'],userLook:['site','user_appearance'],fallback:['routing','fallback'],streamGuard:['routing','stream_guard'],alertDown:['site','alert_down'],alertBalance:['site','alert_balance']};if(!map[key])throw new Error('未知设置');const[group,field]=map[key];await saveSetting(group,{[field]:!S.sw[key]});}render();},
  async schedSw(){await saveSetting('routing',{sticky:!S.sched.sticky});render();},
  async payToggle(el){await saveSetting('site',{payments:{...PAY,[el.dataset.k||el.dataset.v]:!PAY[el.dataset.k||el.dataset.v]}});render();},
  async payGo(){await API.post('/api/payments',{provider:S.payBy,amount_micros:micros(S.payAmt)});await redrawData();},
  async bgPick(el){lookConf().global=['inherit','site'].includes(el.dataset.v)?null:el.dataset.v;await persistLook();render();},
  async bgSide(){lookConf().side=!lookConf().side;await persistLook();render();},
  async bgUrl(){const url=new URL(S.bgUrl);if(!['http:','https:'].includes(url.protocol)||url.username||url.password)throw new Error('请输入不含认证信息的 HTTP(S) 图片地址');const id='url-'+newUuid();const asset={id,name:'自定义地址',url:url.href,external:true};S.bg.custom.push(asset);lookConf().global=id;if(lookUser())await savePreference({external_backgrounds:[...(D.preferences.external_backgrounds||[]),asset]});await persistLook();S.bgUrl='';render();},
  async bgPagesReset(){lookConf().pages={};await persistLook();render();},
  async bgReset(){if(lookUser())S.bgU=BGU_DEFAULT();else S.bg={...BG_DEFAULT(),custom:S.bg.custom};await persistLook();render();},
  bgClear(){confirmAction('清除自定义图片','只删除当前账户拥有的自定义图片，并清除对应背景引用。',async()=>{const owned=D.assets.filter(a=>a.owner_id===ME),external=lookUser()?D.preferences.external_backgrounds||[]:D.settings.appearance?.custom||[],removed=new Set([...owned,...external].map(a=>a.id));for(const a of owned)await API.delete(pathId('assets',a.id));S.bg.custom=S.bg.custom.filter(a=>!removed.has(a.id));const conf=lookConf();if(removed.has(conf.global))conf.global=lookUser()?null:'none';for(const [key,id] of Object.entries(conf.pages))if(removed.has(id))delete conf.pages[key];if(lookUser())await savePreference({external_backgrounds:[]});await persistLook();await redrawData();closeOv();});},
  async todo(el){
    const tag=el.dataset.todo,text=el.textContent.trim();
    if(tag==='user')await openResourceOverlay('user','new');
    else if(tag==='job')await openResourceOverlay('job','new');
    else if(['logs','ledger','keys','daily'].includes(tag))await exportCurrent(tag);
    else if(S.page==='models'){if(text.includes('层'))await openResourceOverlay('routes');else await openResourceOverlay('model',text.includes('编辑')?S.model:'new');}
    else if(S.page==='users')await openResourceOverlay('user','new');
    else if(S.page==='tasks')await openResourceOverlay('job','new');
    else if(S.page==='settings')await saveAllSettings();
    else{const kind=S.page==='wallet'?'ledger':S.page==='stats'?(el.closest('.card')?.textContent.includes('每日明细')?'daily':'keys'):'logs';await exportCurrent(kind);}
  },
});
async function exportCurrent(kind){
  const query=new URLSearchParams({kind});if(S.role==='user')query.set('user_id',ME);
  if(kind!=='ledger'){const range=drRange(kind==='logs'?'logs':'trend');query.set('from',displayDateIso(range.from));query.set('to',displayDateIso(range.to||drMidnight(1)));}
  if(kind==='logs'){
    if(S.role==='user')query.set('mode','mine');
    if(S.logStream!=='all')query.set('stream',S.logStream);
    if(S.logQuery)query.set('query',S.logQuery);
    if(S.logModel!=='all')query.set('model',S.logModel);
    if(S.role==='admin'&&S.logCh!=='all')query.set('channel_id',S.logCh);
    query.set('filter',S.logFilter);
  }
  if(kind==='ledger'){query.set('from','1970-01-01T00:00:00Z');query.set('to',new Date().toISOString());if(S.walletType!=='all')query.set('ledger_type',({recharge:'recharge',usage:'usage',adjustment:'adjustment_group','充值':'recharge','消费':'usage','调整':'adjustment_group'})[S.walletType]||S.walletType);}

  await API.download('/api/export?'+query,`${kind}-${ymd(NOW)}.csv`);
}
window.relayInput=t=>{
  if('clientKind' in t.dataset||'clientVersion' in t.dataset||'clientUa' in t.dataset){editClientPicker(t);return;}
  if(t.dataset.keyMq!==undefined){
    const box=t.closest('[data-msel="keyModels"]'),q=t.value.trim().toLowerCase();
    let visible=0;
    box?.querySelectorAll('.msel-opt').forEach(opt=>{const hide=Boolean(q&&!opt.dataset.mname.includes(q));opt.hidden=hide;if(!hide)visible++;});
    const empty=box?.querySelector('[data-key-mempty]');
    if(empty)empty.hidden=visible>0;
    return;
  }
  if(t.dataset.priceField||t.dataset.limitField){delete t.dataset.auto;t.dataset.manual='1';refreshPriceStatus(t.closest('form'));syncFreeConfirm(t.closest('form'));}
  else if('priceKey' in t.dataset){syncModelPrices(t.closest('form'));}
  else if(t.name==='image_price'||t.name==='image_edit_price'||t.dataset.imageField==='price'||t.dataset.imageField==='edit_price'){syncFreeConfirm(t.closest?.('form'));}
  else if(t.dataset.trendField){const row=pendingTrends().trend_categories[+t.dataset.index];row[t.dataset.trendField]=t.dataset.trendField==='patterns'?t.value.split(/[,，\n]+/).map(s=>s.trim()).filter(Boolean):t.value;}
  else if(t.dataset.trendOther)pendingTrends()[t.dataset.trendOther]=t.value;
  else if(t.dataset.q){S[t.dataset.q]=t.value;pgFirst();if(t.dataset.q==='modelQuery'){const caret=t.selectionStart;renderOverlay();const box=$('#overlay [data-q]');box?.focus();box?.setSelectionRange(caret,caret);}else if(TABLE&&$('#tbl')){const tbl=$('#tbl');tbl.innerHTML=TABLE();if(typeof I18N!=='undefined')I18N.apply(tbl);drawBatch();}}
  else if(t.dataset.keep)S[t.dataset.keep]=t.value;
  else if(t.dataset.bgnum){lookConf()[t.dataset.bgnum]=+t.value;applyBg();const output=t.parentNode.querySelector('output');if(output)output.textContent=t.value+t.dataset.unit;}
  else if(t.dataset.mlistQ!==undefined){S.modelListQuery=t.value;const box=$('#mlist-items');if(box){const cur=(MODELS.find(x=>x.name===S.model)||MODELS[0])?.name||'';box.innerHTML=modelListItems(cur);}}
  else if(t.dataset.obQ!==undefined&&S.onboard){
    S.onboard.query=t.value;
    const tbody=$('#ob-tbody');
    if(tbody){
      const rows=onboardFilteredRows(S.onboard);
      tbody.innerHTML=onboardRowsHtml(S.onboard,chan(S.onboard.channelId),rows);
      const allCk=$('#overlay [data-act="obAllToggle"]');
      if(allCk)allCk.checked=rows.length>0&&rows.every(r=>r.checked);
    }else renderOverlay();
  }
  else if(t.dataset.obManual!==undefined&&S.onboard){S.onboard.manual=t.value;}
  else if(t.dataset.obBatchImgPrice!==undefined&&S.onboard){S.onboard.batchImagePrice=t.value;}
  else if(t.dataset.ob&&S.onboard){
    const [idx,field]=t.dataset.ob.split('.'),row=S.onboard.rows[+idx];
    if(row&&t.type!=='checkbox'){
      if(field==='publicName'){
        row.publicName=t.value;
        const ex=MODELS.find(m=>m.name===t.value.trim());
        row.mode=ex?'attach':'create';
        if(!ex&&row.mode==='create')applyOnboardCatalog(row);
        syncOnboardName(t,row);
      }else if(field==='input'||field==='output'||field==='imagePrice'){
        row[field]=t.value;row.matched=false;
      }else if(field==='weight'){
        row.weight=t.value;
      }
      if(['publicName','input','output','imagePrice'].includes(field))updateOnboardFoot();
    }
  }
  else if(t.dataset.rt&&S.routeEdit){
    const [ti,ri,field]=t.dataset.rt.split('.'),r=S.routeEdit[+ti]?.[+ri];
    if(r&&field!=='channel_id'){r[field]=field==='weight'?Math.max(0,parseInt(t.value||'0',10)||0):t.value;S.routeDirty=true;syncRouteEditorUi();}
  }
  else if(t.dataset.bind&&S.draft){
    const keys=t.dataset.bind.split('.');let target=S.draft;while(keys.length>1)target=target[keys.shift()];target[keys[0]]=t.value;
    const todo=$('#ov-todo');if(todo)todo.textContent=draftTodo(S.draft);
    const advTab=$('#overlay #ch-tab-advanced');
    if(advTab&&typeof chAdvancedCount==='function'){
      const count=chAdvancedCount(S.draft),badge=advTab.querySelector('.ch-tab-badge');
      if(count){if(badge){badge.textContent=String(count);badge.setAttribute('aria-label',`已自定义 ${count} 项`);}else advTab.insertAdjacentHTML('beforeend',`<span class="ch-tab-badge" aria-label="已自定义 ${count} 项">${count}</span>`);}
      else if(badge)badge.remove();
    }
  }
};
window.relayChange=async t=>{
  try{
    if('clientKind' in t.dataset||'clientVersion' in t.dataset||'clientUa' in t.dataset){editClientPicker(t);return;}
    if(t.dataset.keyMpick!==undefined){syncKeyModelPicker(t);return;}
    if(t.dataset.trendField||t.dataset.trendOther)window.relayInput(t);
    else if(t.dataset.chMfilter!==undefined){S.chModelFilter=t.value;renderOverlay();}
    else if(t.dataset.obCh!==undefined){await openOnboardModal(t.value);}
    else if(t.dataset.obFlt!==undefined&&S.onboard){S.onboard.filter=t.value;syncOnboardTable();}
    else if(t.dataset.obDefgroup!==undefined&&S.onboard){S.onboard.defaultGroupId=t.value;}
    else if(t.dataset.ob&&S.onboard){
      const [idx,field]=t.dataset.ob.split('.'),row=S.onboard.rows[+idx];
      if(!row)return;
      if(field==='checked'||field==='free'){
        row[field]=t.checked;
        if(field==='free'&&t.checked){row.input='0';row.output='0';row.imagePrice='0';}
        syncOnboardRow(t,row);
      }
      else if(field==='mode'||field==='purpose'){row[field]=t.value;syncOnboardRow(t,row);}
      else if(field==='tier'){row.tier=Number(t.value)||0;}
      else if(field==='publicName'||field==='weight')window.relayInput(t);
    }
    else if(t.dataset.rt&&S.routeEdit){
      const [ti,ri,field]=t.dataset.rt.split('.'),r=S.routeEdit[+ti]?.[+ri];
      if(!r)return;
      if(field==='channel_id'){
        const oldCh=chan(r.channel_id),oldName=(r.upstream_model||'').trim();
        r.channel_id=t.value;
        const ch=chan(t.value),avail=ch?.avail||[];
        const exact=avail.find(m=>m===S.model)||avail.find(m=>m.toLowerCase()===S.model.toLowerCase());
        const sameOld=oldName&&avail.includes(oldName);
        if(!oldName){
          r.upstream_model=exact||avail[0]||S.model;
        }else if(!sameOld&&avail.length&&(oldName===S.model||oldCh?.avail?.includes(oldName))){
          r.upstream_model=exact||avail[0];
        }
      }else if(field==='weight'){r.weight=num(t.value,'权重',0,100000);}
      else{r[field]=t.value;}
      S.routeDirty=true;
      if(field==='channel_id')render();
      else syncRouteEditorUi();
    }
    else if(t.dataset.sel){if(t.dataset.sel==='siteName')await saveSetting('site',{name:t.value.trim()});if(['playImageOperation','playImageAPI','playModel','playMode','playUser','playCh'].includes(t.dataset.sel))resetPlayContext();S[t.dataset.sel]=t.value;pgFirst();if(t.dataset.sel==='playMode'){S.playModel=MODELS.find(m=>m.enabled!==false&&Boolean(m.raw.config?.image_generation)===(t.value==='image'))?.name||'';}if(['playImageOperation','playModel','playMode'].includes(t.dataset.sel))clearPlayImageInputs();if(['playModel','playMode'].includes(t.dataset.sel)){S.playImageOperation='generate';S.playCh='auto';S.playImageVariant='0';S.playImageCount='1';S.playImageAPI='images';}render();}
    else if(t.dataset.pgsize){const state=pgState(t.dataset.pgsize);state.size=+t.value;state.p=1;render();}
    else if(t.dataset.grate){const group=GROUPS.find(g=>g.name===t.dataset.grate);await mutation('分组倍率已更新',()=>API.patch(pathId('groups',group.id),{rate_ppm:micros(t.value,'倍率')}),{close:false});}
    else if(t.dataset.mgroup){const group=GROUPS.find(g=>g.name===t.value)||GROUPS.find(g=>g.name==='default');await mutation('定价分组已更新',()=>API.patch(pathId('models',S.model),{group_id:group.id}),{close:false});}
    else if(t.dataset.wladd&&t.value){await saveSetting('guard',{whitelist:[...new Set([...GUARD.whitelist,t.value])]});render();}
    else if(t.dataset.gcfg){await saveSetting('guard',{[t.dataset.gcfg==='banAfter'?'ban_after':t.dataset.gcfg]:t.dataset.gcfg==='banAfter'?num(t.value,'连续命中次数'):t.value});render();}
    else if(t.dataset.bgpage){if(t.value==='inherit')delete lookConf().pages[t.dataset.bgpage];else lookConf().pages[t.dataset.bgpage]=t.value;await persistLook();render();}
    else if(t.dataset.bgnum){await persistLook();}
    else if(t.dataset.bgfile){const file=t.files?.[0];if(file){if(!['image/png','image/jpeg','image/webp'].includes(file.type)||file.size>5*1024*1024)throw new Error('图片须为 PNG、JPEG 或 WebP，且不超过 5 MB');const result=await API.request('/api/assets?'+new URLSearchParams({name:file.name,shared:String(!lookUser())}),{method:'POST',body:file,headers:{'Content-Type':file.type}});const asset=result.item;D.assets.push(asset);S.bg.custom.push({id:asset.id,name:asset.name,url:asset.url,owner:ME,shared:asset.shared});lookConf().global=asset.id;await persistLook();render();toast('背景图片已保存');}}
    else if(t.dataset.lcfg){const key=t.dataset.lcfg;await saveSetting('limits',{[key==='reserve'?'reserve_percent':'cooldown_seconds']:num(t.value,key,key==='reserve'?50:0,key==='reserve'?100:525600)*(key==='cooldown'?60:1)});render();}
    else if(t.dataset.cfg){await saveSetting('routing',{[t.dataset.cfg==='ttfb'?'ttfb_seconds':'total_seconds']:num(t.value,'超时',1,3600)});render();}
    else if(t.dataset.cfgs){if(t.dataset.cfgs==='baseUrl')await saveSetting('site',{public_base_url:t.value.trim().replace(/\/+$/,'')});else if(t.value!=='/v1')throw new Error('当前 OpenAI 兼容入口固定为 /v1');render();}
    else if(t.dataset.sched){const map={stickyMin:'sticky_minutes',failN:'failure_threshold'};await saveSetting('routing',{[map[t.dataset.sched]]:num(t.value,'调度配置',1)});render();}
    else if(t.dataset.schedsel){const map={noSession:'no_session',cacheSwap:'cache_swap',pick:'pick'};await saveSetting('routing',{[map[t.dataset.schedsel]]:t.value});render();}
    else if(t.dataset.ecfg){await saveSetting('errors',{[t.dataset.ecfg]:t.value});render();}
    else if(t.dataset.ubudget||t.dataset.unotify){const u=me();await API.post('/api/wallet/preferences',{budget_micros:t.dataset.ubudget?micros(t.value):micros(u.budget),notify_below_micros:t.dataset.unotify?micros(t.value):micros(u.notifyBelow)});await redrawData();toast('提醒设置已保存');}
    else if(t.dataset.defcap){
      const box=t.closest('[data-defcaps]');
      const caps=[...(box?.querySelectorAll('input[data-defcap]:checked')||[])].map(el=>el.value);
      S.pendingSettings=S.pendingSettings||{};S.pendingSettings.site=S.pendingSettings.site||{};
      S.pendingSettings.site.default_model_capabilities=caps;
    }
    else if(t.dataset.probeJob){
      S.pendingProbeJob=S.pendingProbeJob||{};
      if(t.dataset.probeJob==='enabled')S.pendingProbeJob.enabled=t.checked;
      else if(t.dataset.probeJob==='every_seconds')S.pendingProbeJob.every_seconds=num(t.value,'探测频率',30,31536000);
    }
    else if(t.dataset.syncJob){
      S.pendingSyncJob=S.pendingSyncJob||{};
      if(t.dataset.syncJob==='enabled')S.pendingSyncJob.enabled=t.checked;
      else if(t.dataset.syncJob==='every_seconds')S.pendingSyncJob.every_seconds=num(t.value,'模型刷新间隔',30,31536000);
    }
    else if(t.dataset.setting){const [group,key]=t.dataset.setting.split('.');S.pendingSettings=S.pendingSettings||{};S.pendingSettings[group]=S.pendingSettings[group]||{};S.pendingSettings[group][key]=t.dataset.valueType==='bool'?t.checked:t.dataset.valueType==='number'?num(t.value,key,0,31536000):t.dataset.valueType==='money'?micros(t.value):t.dataset.valueType==='list'?t.value.split(/[，,\s]+/).filter(Boolean):t.dataset.valueType==='json'?JSON.parse(t.value||'{}'):t.value;}
    else if(t.dataset.bind&&S.draft){window.relayInput(t);if(t.dataset.redraw)renderOverlay();}
  }catch(error){toast(ferror(error),'critical');}
};

/* ---------- 内置模型价格表：只给表单预填，计费始终按公开模型上保存的标价 ---------- */
const PRICE_FIELDS=[['input','输入'],['output','输出'],['cache_read','缓存读取'],['cache_write','缓存写入']];
/* 厂商的上下文与输出上限：只在新建时随匹配填入；默认输出不超过 8192，避免未指定上限的请求按最大输出预留 */
const LIMIT_FIELDS=[['context_window','128000',item=>item.context_window],['max_output_tokens','4096',item=>item.max_output_tokens],['default_output_tokens','',item=>item.max_output_tokens&&Math.min(item.max_output_tokens,8192)]];
let CATALOG_INDEX={items:null,map:null};
/* 只做确定性匹配：忽略大小写、去掉 provider/ 前缀、去掉日期或 -latest 后缀；不做前缀或模糊匹配 */
function catalogMatch(name){
  const items=D.catalog?.items,raw=String(name??'').trim().toLowerCase();
  if(!Array.isArray(items)||!raw)return null;
  if(CATALOG_INDEX.items!==items)CATALOG_INDEX={items,map:new Map(items.map(item=>[String(item.name).toLowerCase(),item]))};
  const strip=key=>key.replace(/(?:-latest|-\d{4}-\d{2}-\d{2}|-\d{8})$/,''),bare=raw.slice(raw.lastIndexOf('/')+1);
  for(const key of new Set([raw,bare,strip(raw),strip(bare)])){const item=key&&CATALOG_INDEX.map.get(key);if(item)return {item,exact:key===raw};}
  return null;
}
function catalogSuggestion(f){
  const name=val(f,'name').trim();
  if(name){
    const match=catalogMatch(name);
    if(match){
      const p=match.item.prices;
      return {...match,asked:name,by:'公开模型名',missing:PRICE_FIELDS.filter(([k])=>k.startsWith('cache')&&p[k]==null).map(([,label])=>label),prices:{input:p.input,output:p.output,cache_read:p.cache_read??p.input,cache_write:p.cache_write??p.input}};
    }
  }
  return {item:null,asked:name};
}
function priceStatusHtml(f,s){
  const c=D.catalog;
  if(!Array.isArray(c?.items))return '内置价格表未加载，请手动填写标价。';
  if(!s.item)return s.asked?`内置价格表里没有「${h(s.asked)}」，请手动填写标价。`:'填写模型名后会自动匹配内置价格表并填入标价，之后仍可手动修改。';
  const manual=PRICE_FIELDS.filter(([k])=>f.elements.namedItem(k)?.dataset.manual).map(([,label])=>label);
  const differs=PRICE_FIELDS.some(([k])=>{try{return micros(val(f,k))!==s.prices[k];}catch(_){return true;}});
  return `${f.dataset.priceMode==='new'?'已匹配':'参考'}内置价格表：<b class="mono">${h(s.item.name)}</b>（${h(s.item.vendor)}，按${s.by}匹配）· ${PRICE_FIELDS.map(([k,label])=>`${label} $${D.dollars(s.prices[k])}`).join(' / ')} · 数据来自 ${h(c.source?.name||'未知来源')}，${h(c.generated_at||'日期未知')}。`
    +(s.item.max_output_tokens?`厂商上限：上下文 ${s.item.context_window} / 输出 ${s.item.max_output_tokens} token${f.dataset.priceMode==='new'?'，已填入':''}。`:'')
    +(s.exact?'':`名称与「${h(s.asked)}」不完全相同，请核对是否为同一模型。`)
    +((s.item.surcharges||[]).length?`厂商对该模型另有计价项：${s.item.surcharges.map(k=>({context:'超过上下文阈值后加价',audio:'音频 token 单独计价',reasoning:'思考输出单独计价'})[k]||'其他计价项').join('、')}；这里只是基础文本价，本站按四项标价计费，请按需上调。`:'')
    +(s.missing.length?`数据源未单列${s.missing.join('、')}价，按输入价填入。`:'')
    +(manual.length?`${manual.join('、')}已手动修改，不会被自动覆盖。`:'')
    +(differs?'当前标价与价格表不同。':'');
}
function refreshPriceStatus(f,s){
  if(!f||f.dataset?.form!=='modelDo')return;
  s=s||catalogSuggestion(f);
  const status=f.querySelector('[data-price-status]');if(status)status.innerHTML=priceStatusHtml(f,s);
  const apply=f.querySelector('[data-price-apply]');if(apply)apply.hidden=!s.item;
}
/* 新建时自动填入未手动改过的项；编辑已有模型时只提示，force（点击套用）才替换 */
function syncModelPrices(f,force=false){
  if(!f||f.dataset?.form!=='modelDo')return;
  const s=catalogSuggestion(f),creating=f.dataset.priceMode==='new';
  for(const [key] of PRICE_FIELDS){
    const input=f.elements.namedItem(key);if(!input)continue;
    if(s.item&&(force||(creating&&!input.dataset.manual))){input.value=String(D.dollars(s.prices[key]));delete input.dataset.manual;if(creating)input.dataset.auto='1';}
    else if(!s.item&&input.dataset.auto){input.value='0';delete input.dataset.auto;}
  }
  for(const [key,fallback,pick] of LIMIT_FIELDS){
    const input=f.elements.namedItem(key),value=s.item?pick(s.item):null;if(!input||!creating)continue;
    if(value&&!input.dataset.manual){input.value=String(value);input.dataset.auto='1';}
    else if(!value&&input.dataset.auto){input.value=fallback;delete input.dataset.auto;}
  }
  refreshPriceStatus(f,s);
  syncFreeConfirm(f);
}
ACT.priceApply=el=>syncModelPrices(el.closest('form'),true);

/* ---------- 内联路由编辑器操作 ---------- */
function syncRouteEditorUi(){
  if(!S.routeEdit)return;
  const m=MODELS.find(x=>x.name===S.model);
  const imgProvider=m?.raw.config?.image_generation?.provider||'';
  S.routeEdit.forEach((tier,ti)=>{
    const tierEl=document.querySelector(`.tier[data-tier="${ti}"]`);
    if(!tierEl)return;
    const tw=sum(tier.filter(r=>{
      const ch=chan(r.channel_id);
      return Number(r.weight)>0&&ch&&(!imgProvider||ch.proto===imgProvider)&&chUsable(ch);
    }),r=>Number(r.weight)||0);
    tier.forEach((r,ri)=>{
      const hop=tierEl.querySelector(`.hop-edit[data-hop="${ri}"]`);
      if(!hop)return;
      const c=chan(r.channel_id);
      const protoBad=Boolean(imgProvider&&c&&c.proto!==imgProvider);
      const ok=!!c&&!protoBad&&chUsable(c)&&Number(r.weight)>0;
      const pc=ok&&tw?Number(r.weight)/tw*100:0;
      hop.classList.toggle('off',!ok);
      const bar=hop.querySelector('.meter i');if(bar)bar.style.width=`${pc}%`;
      const pctEl=hop.querySelector('.pct');if(pctEl)pctEl.textContent=ok?pc.toFixed(0)+'%':'跳过';
    });
  });
  const dirtyBar=$('#route-dirty-bar');
  if(dirtyBar)dirtyBar.classList.toggle('dirty-bar',!!S.routeDirty);
  const actions=$('#route-dirty-actions');
  if(actions){
    const hasSave=Boolean(actions.querySelector('[data-act="rtSave"]'));
    if(S.routeDirty&&!hasSave){
      actions.innerHTML='<span class="sub small" style="font-weight:600;color:var(--accent)">路由有未保存的修改</span><button type="button" class="btn sm" data-act="rtReset">还原</button><button type="button" class="btn sm primary" data-act="rtSave">保存路由</button>';
    }else if(!S.routeDirty&&hasSave){
      actions.innerHTML='';
    }
  }
  const mergeBtn=document.querySelector('[data-form="mergeModelRoutes"] button');
  if(mergeBtn)mergeBtn.disabled=!!S.routeDirty;
}
Object.assign(ACT,{
  rtAddTier(){
    const m=MODELS.find(x=>x.name===S.model);if(!m)return;
    ensureRouteEdit(m);
    S.routeEdit.push([]);
    S.routeDirty=true;render();
  },
  rtDelTier(el){
    if(!S.routeEdit)return;
    S.routeEdit.splice(+el.dataset.i,1);
    S.routeDirty=true;render();
  },
  rtMoveTier(el){
    if(!S.routeEdit)return;
    const i=+el.dataset.i,j=i+(+el.dataset.d);
    if(j>=0&&j<S.routeEdit.length)[S.routeEdit[i],S.routeEdit[j]]=[S.routeEdit[j],S.routeEdit[i]];
    S.routeDirty=true;render();
  },
  rtAddRow(el){
    const m=MODELS.find(x=>x.name===S.model);if(!m)return;
    ensureRouteEdit(m);
    const ti=+el.dataset.i,used=new Set(S.routeEdit.flat().map(r=>r.channel_id));
    const imgProvider=m.raw.config?.image_generation?.provider||'';
    const candidates=CHANNELS.filter(x=>!used.has(x.id)&&(!imgProvider||x.proto===imgProvider));
    if(!candidates.length){
      throw new Error(imgProvider?`当前没有未使用的 ${PROTO[imgProvider]||imgProvider} 渠道，请先在「渠道」页添加或更换渠道`:'所有可用渠道都已在该模型的路由中');
    }
    const rank=x=>(x.enabled&&x.avail?.includes(m.name)?0:x.enabled?1:2);
    candidates.sort((a,b)=>rank(a)-rank(b));
    const c=candidates[0];
    const up=c.avail?.includes(m.name)?m.name:(c.avail?.[0]||m.name);
    S.routeEdit[ti].push({channel_id:c.id,upstream_model:up,weight:100});
    S.routeDirty=true;render();
  },
  rtDelRow(el){
    if(!S.routeEdit)return;
    S.routeEdit[+el.dataset.i]?.splice(+el.dataset.j,1);
    S.routeDirty=true;render();
  },
  rtReset(){
    S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;render();
  },
  async rtSave(){
    if(!S.routeEdit)return;
    const routes=[];const seen=new Set();
    for(const tier of S.routeEdit){
      const clean=[];
      for(const r of tier){
        if(!r.channel_id)throw new Error('请选择渠道');
        const up=String(r.upstream_model||'').trim();
        if(!up)throw new Error('上游模型名不能为空');
        if(seen.has(r.channel_id))throw new Error('同一渠道不能重复出现在多个路由层');
        seen.add(r.channel_id);
        clean.push({channel_id:r.channel_id,upstream_model:up,weight:num(r.weight,'权重',0,100000)});
      }
      if(clean.length)routes.push(clean);
    }
    await mutation('路由已保存',async()=>{
      const res=await API.patch(pathId('models',S.model),{routes});
      S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;
      return res;
    },{close:false});
  },
});

/* ---------- 从渠道批量上线模型 ---------- */
function applyOnboardCatalog(row){
  const m=catalogMatch(row.publicName)||catalogMatch(row.upstream);
  if(m){
    row.input=String(D.dollars(m.item.prices.input));
    row.output=String(D.dollars(m.item.prices.output));
    row.cache_read=String(D.dollars(m.item.prices.cache_read??m.item.prices.input));
    row.cache_write=String(D.dollars(m.item.prices.cache_write??m.item.prices.input));
    row.context_window=m.item.context_window||128000;
    row.max_output_tokens=m.item.max_output_tokens||4096;
    row.capabilities=D.defaultModelCapabilities();
    row.matched=true;
  }else{
    row.matched=false;
  }
}
function buildOnboardRow(channelId,rawUpstream,checked=false){
  const upstream=upstreamId(chan(channelId)?.proto,rawUpstream);
  const sameUpstream=route=>upstreamId(chan(route.channel_id)?.proto,route.upstream_model)===upstream;
  const bound=MODELS.filter(model=>model.routes.flat().some(route=>route.channel_id===channelId&&sameUpstream(route)));
  const matches=MODELS.filter(model=>model.enabled&&model.raw.config?.listed!==false&&model.routes.flat().some(sameUpstream)&&!modelRouteOf(model.name,channelId));
  const named=MODELS.find(model=>model.name===upstream);
  const exact=named&&(!modelRouteOf(named.name,channelId)||bound.includes(named))?named:null;
  const choices=bound.length?bound:matches;
  const existing=bound.length===1?bound[0]:exact||(choices.length===1?choices[0]:null);
  const ambiguous=!existing&&(!!named||choices.length>1);
  const saved=existing&&chRoutes(channelId).find(route=>route.model===existing.name);
  const row={
    upstream,
    publicName:existing?.name||(ambiguous?'':upstream),
    alreadyBound:!!bound.length,
    ambiguous,
    checked:checked&&!bound.length&&!ambiguous,
    mode:existing||ambiguous?'attach':'create',
    input:'',output:'',cache_read:'',cache_write:'',purpose:'text',imagePrice:'',
    free:false,
    weight:saved?.weight??100,
    tier:saved?.tier??0,
    context_window:128000,
    max_output_tokens:4096,
    capabilities:D.defaultModelCapabilities(),
    matched:false,
  };
  if(row.mode==='create')applyOnboardCatalog(row);
  return row;
}
function syncOnboardName(input,row){
  const element=input.closest?.('tr');if(!element)return;
  const ob=S.onboard,template=document.createElement('tbody');
  template.innerHTML=onboardRowsHtml(ob,chan(ob.channelId),[row]);
  const next=template.firstElementChild,mode=element.querySelector('[data-ob$=".mode"]');
  element.className=next.className;
  element.cells[1].innerHTML=next.cells[1].innerHTML;
  mode.querySelector('option[value="attach"]').textContent=next.querySelector('option[value="attach"]').textContent;
  if(mode.value!==row.mode){
    element.cells[3].innerHTML=next.cells[3].innerHTML;
    element.cells[4].innerHTML=next.cells[4].innerHTML;
  }else if(row.mode==='attach'){
    element.cells[4].innerHTML=next.cells[4].innerHTML;
  }else{
    // Keep price controls attached while focus leaves the public name field.
    // Replacing the dialog here can drop the next input event and save a zero price.
    for(const field of ['input','output','imagePrice']){
      const control=element.querySelector(`[data-ob$=".${field}"]`);if(control)control.value=row[field];
    }
    element.querySelector('[data-ob-price-note]').textContent=row.purpose==='image'?'生成/编辑同价；无需逐规格配置':row.matched?'已匹配价格表':'';
  }
}
function syncOnboardRow(target,row){
  const ob=S.onboard;if(!ob)return;
  const tr=target?.closest?.('tr');
  if(!tr||!tr.parentNode){updateOnboardFoot();return;}
  const tpl=document.createElement('tbody');
  tpl.innerHTML=onboardRowsHtml(ob,chan(ob.channelId),[row]);
  const next=tpl.firstElementChild;
  if(next){
    if(typeof tr.replaceWith==='function')tr.replaceWith(next);
    else tr.parentNode.replaceChild(next,tr);
  }
  const rows=onboardFilteredRows(ob);
  const allCk=$('#overlay [data-act="obAllToggle"]');
  if(allCk)allCk.checked=rows.length>0&&rows.every(r=>r.checked);
  updateOnboardFoot();
}
function syncOnboardTable(){
  const ob=S.onboard;if(!ob)return;
  const tbody=$('#ob-tbody'),wrap=$('#overlay .ob-tbl-wrap'),ovBody=$('#overlay .ov-b');
  if(!tbody){renderOverlay();return;}
  const wrapTop=wrap?wrap.scrollTop:0,bodyTop=ovBody?ovBody.scrollTop:0;
  const rows=onboardFilteredRows(ob);
  tbody.innerHTML=onboardRowsHtml(ob,chan(ob.channelId),rows);
  if(typeof I18N!=='undefined')I18N.apply(tbody);
  const allCk=$('#overlay [data-act="obAllToggle"]');
  if(allCk)allCk.checked=rows.length>0&&rows.every(r=>r.checked);
  updateOnboardFoot();
  if(wrap)wrap.scrollTop=wrapTop;
  if(ovBody)ovBody.scrollTop=bodyTop;
}
function updateOnboardFoot(){
  const ob=S.onboard;if(!ob)return;
  const picked=ob.rows.filter(r=>r.checked);
  const miss=picked.filter(onboardMissingPrice);
  const hint=$('#ob-foot-hint')||$('#overlay .ov-f .sp .mut');
  if(hint){
    const raw=`已选 ${picked.length} 项${miss.length?` · 还有 ${miss.length} 项新建模型需填标价或勾选免费`:''}`;
    hint.textContent=typeof I18N!=='undefined'?I18N.text(raw):raw;
  }
  const btn=$('#overlay [data-act="obSubmit"]');
  if(btn){
    const lbl=typeof I18N!=='undefined'?I18N.text(`上线所选（${picked.length}）`):`上线所选（${picked.length}）`;
    const busy=typeof I18N!=='undefined'?I18N.text('上线中'):'上线中';
    btn.disabled=ob.submitting||!picked.length;btn.innerHTML=busyLbl(ob.submitting,lbl,busy);
  }
}
async function openOnboardModal(channelId){
  const c=chan(channelId)||CHANNELS[0];
  if(!c)throw new Error('请先添加渠道');
  const defGroup=(GROUPS.find(g=>g.name==='default')||GROUPS[0])?.id||'';
  const availIds=[...new Set(c.avail.map(up=>upstreamId(c.proto,up)))];
  const availSet=new Set(availIds);
  const rows=availIds.map(up=>buildOnboardRow(c.id,up,true));
  const extraBound=[...new Set(chRoutes(c.id).map(r=>upstreamId(c.proto,r.upstream_model)))].filter(up=>!availSet.has(up));
  for(const up of extraBound){
    const row=buildOnboardRow(c.id,up,false);
    row.offline=true;
    rows.push(row);
  }
  S.onboard={channelId:c.id,rows,query:'',filter:'all',manual:'',batchImagePrice:'',defaultGroupId:defGroup,fetching:false,submitting:false};
  S.ov={type:'onboard',id:c.id};S.draft=null;S.draftBaseline=null;
  renderOverlay(true);
}
Object.assign(ACT,{
  openOnboard:el=>openOnboardModal(el.dataset.id||CHANNELS[0]?.id),
  async obFetch(){
    const ob=S.onboard;if(!ob)return;
    ob.fetching=true;renderOverlay();
    try{
      const r=await API.post(pathId('channels',ob.channelId)+'/models');
      const proto=chan(ob.channelId)?.proto;
      const names=[...new Set((r.discovered_models||[]).map(up=>upstreamId(proto,up)))];
      const nameSet=new Set(names);
      if(r.item){
        const idx=D.raw.channels.findIndex(c=>c.id===ob.channelId);
        if(idx>=0)D.raw.channels[idx]=r.item;
        D.rebuild();
        if(S.page==='channels')render();
      }
      const prevByUp=new Map(ob.rows.map(x=>[x.upstream,x]));
      const boundSet=new Set(chRoutes(ob.channelId).map(route=>upstreamId(proto,route.upstream_model)));
      let added=0,removed=0;
      const nextRows=[];
      for(const up of names){
        const prev=prevByUp.get(up);
        if(prev){prev.offline=false;prev.alreadyBound=boundSet.has(up);nextRows.push(prev);}
        else{nextRows.push(buildOnboardRow(ob.channelId,up,true));added++;}
      }
      for(const prev of ob.rows){
        if(!nameSet.has(prev.upstream)){
          if(boundSet.has(prev.upstream)){
            prev.offline=true;prev.alreadyBound=true;prev.checked=false;
            nextRows.push(prev);
          }else{
            removed++;
          }
        }
      }
      const seenNext=new Set(nextRows.map(x=>x.upstream));
      for(const up of boundSet){
        if(!seenNext.has(up)){
          const row=buildOnboardRow(ob.channelId,up,false);
          row.offline=true;
          nextRows.push(row);
        }
      }
      ob.rows=nextRows;
      const offlineCount=nextRows.filter(x=>x.offline).length;
      toast(`已同步 ${names.length} 个上游模型${added?`，新增 ${added} 个`:''}${removed?`，移除 ${removed} 个已下线`:''}${offlineCount?`；${offlineCount} 个已上线模型不在最新列表`:''}`);
    }finally{ob.fetching=false;renderOverlay();}
  },
  obManual(){
    const ob=S.onboard;if(!ob)return;
    const up=upstreamId(chan(ob.channelId)?.proto,ob.manual||'');if(!up)throw new Error('请输入上游模型 ID');
    if(!ob.rows.some(r=>r.upstream===up))ob.rows.unshift(buildOnboardRow(ob.channelId,up,true));
    ob.manual='';renderOverlay();
  },
  obAll(el){
    const ob=S.onboard;if(!ob)return;
    const v=el.dataset.v,rows=onboardFilteredRows(ob);
    for(const r of rows){
      r.checked=v==='on'?true:v==='off'?false:!r.alreadyBound;
    }
    syncOnboardTable();
  },
  obAllToggle(el){
    const ob=S.onboard;if(!ob)return;
    for(const r of onboardFilteredRows(ob))r.checked=el.checked;
    syncOnboardTable();
  },
  obImagePurpose(){
    const ob=S.onboard;if(!ob)return;
    for(const row of ob.rows)if(row.checked&&row.mode==='create')row.purpose='image';
    syncOnboardTable();
  },
  obBatchFree(){
    const ob=S.onboard;if(!ob)return;
    let count=0;
    for(const r of ob.rows){
      if(r.checked&&r.mode==='create'){r.free=true;r.input='0';r.output='0';r.imagePrice='0';count++;}
    }
    if(!count)throw new Error('请先勾选至少一个新建模型');
    syncOnboardTable();
    toast(`已将 ${count} 个新建模型设为免费`);
  },
  obBatchImagePrice(){
    const ob=S.onboard;if(!ob)return;
    const raw=String($('#overlay [data-ob-batch-img-price]')?.value??ob.batchImagePrice??'').trim();
    if(!raw)throw new Error('请先输入生图单价');
    const amount=micros(raw,'生图单价');
    if(!amount)throw new Error('生图单价须大于 0；如需免费请点「所选新建设为免费」');
    const formatted=String(D.dollars(amount));
    let count=0;
    for(const r of ob.rows){
      if(r.checked&&r.mode==='create'&&r.purpose==='image'){r.imagePrice=formatted;r.free=false;count++;}
    }
    if(!count)throw new Error('请先勾选新建模型并设为生图用途');
    ob.batchImagePrice=formatted;
    syncOnboardTable();
    toast(`已为 ${count} 个生图模型填入单价 $${formatted}`);
  },
  async obSubmit(){
    const ob=S.onboard;if(!ob)return;
    const picked=ob.rows.filter(r=>r.checked);
    if(!picked.length)throw new Error('请至少勾选一个模型');
    const seenPub=new Set(),items=[];
    for(const r of picked){
      const public_name=r.publicName.trim();
      if(!public_name)throw new Error(`请填写「${r.upstream}」的对外公开名`);
      if(seenPub.has(public_name))throw new Error(`一次批量上线中公开模型名「${public_name}」不能重复`);
      seenPub.add(public_name);
      const weight=num(r.weight,'路由权重',1,100000);
      const tier=Number(r.tier)||0;
      if(r.mode==='attach'){
        if(!MODELS.some(m=>m.name===public_name))throw new Error(`公开模型「${public_name}」尚不存在，请改选「新建公开模型」`);
        items.push({upstream_model:r.upstream,public_name,mode:'attach',weight,tier});
      }else{
        if(MODELS.some(m=>m.name===public_name))throw new Error(`公开模型「${public_name}」已存在，请改选「挂载到已有模型」`);
        if(r.purpose==='image'){
          const provider=chan(ob.channelId)?.proto;
          if(!['openai','gemini'].includes(provider))throw new Error('生图须使用 OpenAI 或 Gemini 原生渠道');
          const price=r.free?0:micros(r.imagePrice,'每张图片标价');
          if(!price&&!r.free)throw new Error(`请填写「${public_name}」每张图片价格或确认免费`);
          items.push({upstream_model:r.upstream,public_name,mode:'create',weight,tier,group_id:ob.defaultGroupId||null,enabled:true,
            prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],
            config:{image_generation:{mode:'passthrough',provider,price_micros:price,max_images:provider==='gemini'?1:4},description:JSON.stringify(imageRequestExample(provider,public_name),null,2)}});
          continue;
        }
        const pin=r.free?0:micros(r.input===''?'0':r.input,'输入标价');
        const pout=r.free?0:micros(r.output===''?'0':r.output,'输出标价');
        if(!r.free&&!pin&&!pout)throw new Error(`新建模型「${public_name}」需填写输入/输出标价，或勾选「免费」`);
        const pcr=r.free?0:(r.cache_read!==''?micros(r.cache_read,'缓存读取标价'):pin);
        const pcw=r.free?0:(r.cache_write!==''?micros(r.cache_write,'缓存写入标价'):pin);
        items.push({
          upstream_model:r.upstream,
          public_name,
          mode:'create',
          weight,
          tier,
          group_id:ob.defaultGroupId||null,
          enabled:true,
          prices:{input:pin,output:pout,cache_read:pcr,cache_write:pcw},
          capabilities:r.capabilities||D.defaultModelCapabilities(),
          config:{vendor:'other',concurrency:100,context_window:r.context_window||128000,max_output_tokens:r.max_output_tokens||4096,description:''},
        });
      }
    }
    ob.submitting=true;renderOverlay();
    try{
      const res=await API.post(pathId('channels',ob.channelId)+'/onboard',{items});
      const firstPub=items[0]?.public_name;
      if(firstPub){S.model=firstPub;S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;}
      S.onboard=null;closeOv();await redrawData();
      toast(`已上线 ${items.length} 个模型（新建 ${res.created?.length||0}，挂载 ${res.updated?.length||0}）`);
    }finally{if(S.onboard){ob.submitting=false;renderOverlay();}}
  },
});
function pendingTrends(){
  S.pendingSettings??={};return S.pendingSettings.statistics??=structuredClone(D.trendConfig());
}
function trendSettingsCard(){
  const c=S.pendingSettings?.statistics||D.trendConfig();
  return `<section class="card" style="grid-column:1/-1"><div class="card-h"><h3>统计趋势分类</h3><span class="sp"></span><button class="btn sm" data-act="trendAdd">添加分类</button></div><div class="card-b stack"><p class="hint">按公开模型名匹配，不区分大小写。支持 *（任意字符）和 ?（单个字符），多条规则用逗号分隔。按从上到下首次命中归类；保存后历史趋势也按新规则展示，账单金额不变。最多 20 个分类。</p>${c.trend_categories.map((g,i)=>`<div class="stack card-b" data-trend-row="${i}" style="border:1px solid var(--line);border-radius:8px"><div class="fgrid">${field('分类名称',`<input class="inp" data-trend-field="name" data-index="${i}" value="${h(g.name)}" maxlength="40">`)}${field('模型匹配规则',`<input class="inp mono" data-trend-field="patterns" data-index="${i}" value="${h(g.patterns.join(', '))}" placeholder="例如 *gemini*, qwen-*">`)}${field('图表颜色',`<input class="inp" type="color" data-trend-field="color" data-index="${i}" value="${h(g.color)}">`)}</div><div class="bar"><button class="btn sm" data-act="trendMove" data-index="${i}" data-delta="-1" ${i?'':'disabled'}>上移</button><button class="btn sm" data-act="trendMove" data-index="${i}" data-delta="1" ${i===c.trend_categories.length-1?'disabled':''}>下移</button><button class="btn sm danger" data-act="trendRemove" data-index="${i}">删除分类</button></div></div>`).join('')}<div class="fgrid">${field('未匹配分类名称',`<input class="inp" data-trend-other="other_label" value="${h(c.other_label)}" maxlength="40">`)}${field('未匹配分类颜色',`<input class="inp" type="color" data-trend-other="other_color" value="${h(c.other_color)}">`)}</div></div></section>`;
}
ACT.trendAdd=()=>{const a=pendingTrends().trend_categories;if(a.length>=20)throw new Error('最多 20 个分类');a.push({id:newUuid(),name:'新分类',patterns:[],color:'#805ad5'});render();};
ACT.trendRemove=el=>{pendingTrends().trend_categories.splice(+el.dataset.index,1);render();};
ACT.trendMove=el=>{const a=pendingTrends().trend_categories,i=+el.dataset.index,j=i+(+el.dataset.delta);if(j>=0&&j<a.length)[a[i],a[j]]=[a[j],a[i]];render();};

function settingsPage(){
  const current=(group,key,fallback)=>S.pendingSettings?.[group]?.[key]??D.settings[group]?.[key]??fallback;
  const input=(group,key,label,fallback='',type='text',hint='')=>{
    const value=current(group,key,fallback),attrs=`data-setting="${group}.${key}" data-value-type="${type}"`;
    if(type==='bool')return `<div class="setrow"><div class="t"><b>${label}</b><small>${hint}</small></div><input type="checkbox" ${attrs} ${value?'checked':''} aria-label="${label}"></div>`;
    const text=type==='money'?D.dollars(value):type==='list'?(value||[]).join(', '):type==='json'?JSON.stringify(value,null,2):value;
    return `<div class="setrow"><div class="t"><b>${label}</b><small>${hint}</small></div>${type==='json'?`<textarea class="inp ta mono" ${attrs} rows="3" aria-label="${label}">${h(text)}</textarea>`:`<input class="inp ${type==='number'?'mono':''}" ${attrs} value="${h(text)}" ${type==='number'?'type="number" min="0"':''} aria-label="${label}">`}</div>`;
  };
  const card=(title,body)=>`<section class="card"><div class="card-h"><h3>${title}</h3></div>${body}</section>`;
  return {t:'设置',sub:'保存后由服务端校验并生效。供应商未配置时，在线支付和邮件不会启用。',act:'<button class="btn primary" data-act="saveSettings">保存设置</button>',body:`<div class="grid g2">
    ${trendSettingsCard()}
    ${card('站点与地址',input('site','name','站点名称',DEFAULT_SITE_NAME)+input('site','public_base_url','对外地址',location.origin)+input('site','timezone','展示时区','Asia/Shanghai','text','支持 Asia/Shanghai 与 UTC')+`<div class="setrow"><div class="t"><b>OpenAI 兼容路径</b><small>Chat Completions、Responses 和模型列表</small></div><span class="mono">/v1</span></div>`)}
    ${card('注册与新用户',input('site','registration','开放注册',false,'bool')+input('site','email_domains','邮箱后缀白名单',[],'list','留空不限；用逗号分隔')+input('site','default_balance_micros','新用户初始余额（美元）',0,'money','初始赠送金额会记录到资金账本')+input('site','default_concurrency','默认用户并发',6,'number')+input('site','default_notify_below_micros','新用户低余额提醒阈值（美元）',5000000,'money','仅设置新用户初始偏好；用户可在钱包修改，0 表示关闭提醒')+input('site','default_rpm','默认 Key RPM',60,'number')+input('site','default_allowed_ips','默认 Key IP 白名单',[],'list'))}
    ${card('转发与故障恢复',input('routing','ttfb_seconds','首字超时（秒）',15,'number')+input('routing','total_seconds','总超时（秒）',600,'number')+input('routing','max_attempts','最多尝试渠道数',3,'number')+input('routing','idle_seconds','流式空闲超时（秒）',60,'number')+input('routing','cooldown_seconds','故障冷却（秒）',300,'number')+input('routing','failure_threshold','连续失败阈值',5,'number')+input('routing','stream_guard','流式空闲保护',true,'bool')+input('routing','failover','出错时换渠道','undelivered','text','undelivered：还没向客户端输出内容时，超时、断连、5xx 自动换下一个渠道；safe：只在连接失败和 401/403/429 时换')+input('routing','missing_usage','缺少用量时的结算','delivered','text','delivered：客户端没收到内容不扣费，收到部分内容按估算扣费；reservation：按整笔预留扣费。两者都标记待核查'))}
    ${card('会话与调度',input('routing','sticky','会话黏性',true,'bool')+input('routing','sticky_minutes','会话过期（分钟）',30,'number')+input('routing','no_session','缺少会话标识时','user-model','text','user-model / prompt-prefix / none')+input('routing','cache_swap','缓存失败处理','key-first','text','key-first / channel-first')+input('routing','pick','同层选择方式','weight','text','weight / cost / latency')+input('routing','fallback','允许模型降级',false,'bool')+input('routing','degrade','按协议配置降级模型',{},'json'))}
    ${card('支付与邮件',`<div class="setrow"><div class="t"><b>在线支付</b><small>需要配置商户与回调后才可启用</small></div></div>${['alipay','wechat','stripe'].map((k,i)=>`<div class="setrow"><div class="t"><b>${['支付宝','微信支付','Stripe'][i]}</b></div>${sw(PAY[k],'payToggle',`data-k="${k}"`,'启用 '+k)}</div>`).join('')}<div class="setrow"><div class="t"><b>邮件服务</b><small>未配置发送服务时不发送提醒</small></div>${st('off','未配置')}</div>`)}
    ${card('日志与隐私',input('site','log_bodies','保存请求与响应正文',false,'bool','默认关闭')+input('site','log_ip','保存来源 IP',true,'bool','兼容 Cloudflare Tunnel 等代理头读取真实来源 IP')+input('site','log_client','保存客户端信息',true,'bool','按实际请求的 User-Agent 显示客户端名称，关闭后新请求不记录')+input('site','geo','联网查询 IP 归属地',true,'bool','联网查询公网来源 IP 的国家与城市并缓存，内网/本地地址本地标注')+input('site','retention_days','明细保留天数',90,'number','审计账本不随调用明细清理'))}
    ${card('渠道默认额度',input('site','default_window_limit_micros','新渠道 5 小时额度（美元）',80000000,'money','只用于新建渠道，0 表示不限')+input('site','channel_balance_alert_micros','上游低余额提醒阈值（美元）',5000000,'money','尚无供应商余额接口时不产生上游余额提醒'))}
    ${(()=>{
      const defCaps=S.pendingSettings?.site?.default_model_capabilities??D.defaultModelCapabilities();
      return card('模型默认能力',`<div class="card-b stack"><p class="hint" style="margin:0">新建公开模型以及从渠道批量上线新模型时，默认勾选的能力项。</p><div class="tags wrap" data-defcaps="1">${MODEL_CAP_LIST.map(([k,n])=>`<label class="tag pick"><input type="checkbox" data-defcap="1" value="${k}" ${defCaps.includes(k)?'checked':''}>${n}</label>`).join('')}</div></div>`);
    })()}
    ${(()=>{
      const probeJob=TASKS.find(t=>t.id==='channel_health')||{id:'channel_health',on:true,everySeconds:300};
      const probeOn=S.pendingProbeJob?.enabled??probeJob.on;
      const probeEvery=S.pendingProbeJob?.every_seconds??probeJob.everySeconds??300;
      return card('渠道探测与告警',
        `<div class="setrow"><div class="t"><b>启用渠道定时探测</b><small>自动探测已启用的渠道并更新健康状态</small></div><input type="checkbox" data-probe-job="enabled" ${probeOn?'checked':''} aria-label="启用渠道定时探测"></div>`
        +`<div class="setrow"><div class="t"><b>渠道探测频率（秒）</b><small>最小 30 秒，例如 300 表示每 5 分钟探测一次</small></div><input class="inp mono" type="number" min="30" max="31536000" data-probe-job="every_seconds" value="${probeEvery}" aria-label="渠道探测频率（秒）"></div>`
        +input('site','alert_down','探测异常/恢复时发通知',true,'bool','关闭后仅记录渠道健康状态，不发送站内告警通知')
        +input('site','alert_balance','余额提醒（站内）',true,'bool','用户低余额与预算通过站内通知提醒；上游余额需供应商查询接口')
        +input('site','webhook','Webhook 地址',''));
    })()}
    ${(()=>{
      const syncJob=TASKS.find(t=>t.id==='model_refresh')||{id:'model_refresh',on:true,everySeconds:3600};
      const syncOn=S.pendingSyncJob?.enabled??syncJob.on;
      const syncEvery=S.pendingSyncJob?.every_seconds??syncJob.everySeconds??3600;
      return card('渠道模型同步',
        `<div class="setrow"><div class="t"><b>启用定时更新渠道模型</b><small>按设定的间隔拉取已启用渠道的最新上游模型列表</small></div><input type="checkbox" data-sync-job="enabled" ${syncOn?'checked':''} aria-label="启用定时更新渠道模型"></div>`
        +`<div class="setrow"><div class="t"><b>模型更新间隔（秒）</b><small>最小 30 秒，例如 1800 表示每 30 分钟更新一次</small></div><input class="inp mono" type="number" min="30" max="31536000" data-sync-job="every_seconds" value="${syncEvery}" aria-label="模型更新间隔（秒）"></div>`
        +input('site','model_refresh_prune','自动剔除渠道已下线模型',false,'bool','拉取到非空列表时自动移除该渠道中已不存在的上游模型路由；拉取失败或空列表不删')
        +input('site','model_refresh_disable_empty','无可用路由时自动停用公开模型',true,'bool','某公开模型最后一条路由被剔除后自动停用，保留标价与配置'));
    })()}
    ${card('用户外观',input('site','user_appearance','允许用户自定义外观',true,'bool')+`<div class="card-b"><a class="btn" href="#/admin/look">管理站点背景</a></div>`)}
  </div>`};
}
async function saveAllSettings(){
  for(const [group,fields] of Object.entries(S.pendingSettings||{}))await saveSetting(group,fields);
  if(S.pendingProbeJob&&Object.keys(S.pendingProbeJob).length){
    await API.patch(pathId('jobs','channel_health'),S.pendingProbeJob);
    S.pendingProbeJob=null;
  }
  if(S.pendingSyncJob&&Object.keys(S.pendingSyncJob).length){
    await API.patch(pathId('jobs','model_refresh'),S.pendingSyncJob);
    S.pendingSyncJob=null;
  }
  S.pendingSettings={};await redrawData();toast('设置已保存');
}
ACT.saveSettings=saveAllSettings;PAGES['admin/settings']=settingsPage;

function publicModelsPage(){
  const visible=MODELS.filter(m=>m.enabled!==false),m=visible.find(m=>m.name===S.umodel)||visible[0];
  if(!m)return {t:'模型',sub:'模型价格、可用状态与近 24 小时实际请求健康状态',body:'<div class="card"><div class="empty">管理员尚未配置可用模型。</div></div>'};
  const g=groupOf(m),usage=statUsage(periodStats('all').models?.find(r=>r.model===m.name)),tk=usage.tok;
  return {t:'模型',sub:'实际售价由模型标价乘分组倍率确定，调用权限还受所用密钥的模型范围限制。',body:`<div class="split"><div class="card mlist">${visible.map(x=>{const bs=modelHealthBuckets(x.name),req=sum(bs,b=>b.req),ok=sum(bs,b=>b.ok),rate=req?(ok/req*100).toFixed(0)+'%':'';return `<button data-act="pickUmodel" data-id="${h(x.name)}" class="${x===m?'on':''}"><div class="n-row"><span class="n">${h(x.name)}</span>${rate?`<span class="tag ${ok===req?'':'line'}">${rate}</span>`:''}</div><div class="m"><span>${x.raw.config?.image_generation?imageStartingPrice(x):money(priceOf(x,0))+' / '+money(priceOf(x,1))}</span><span>${h(groupOf(x).name)}</span></div></button>`;}).join('')}</div><div class="card"><div class="sec"><h2 class="mono">${h(m.name)}</h2><p class="sub model-description">${h(m.desc)}</p><div class="tags">${m.caps.map(c=>`<span class="tag">${h(c)}</span>`).join('')}<span class="tag line">${h(g.name)} ×${g.rate}</span></div></div>${modelHealthSection(m.name)}<div class="sec">${m.raw.config?.image_generation?imagePriceTable(m):`<div class="sec-t">价格（美元 / 百万 token）</div><table class="tbl"><thead><tr><th></th><th>输入</th><th>输出</th><th>缓存读取</th><th>缓存写入</th></tr></thead><tbody><tr><td>标价</td>${m.p.map(v=>`<td class="mono">${money(v)}</td>`).join('')}</tr><tr><td>你的价格</td>${m.p.map((v,i)=>`<td class="mono"><b>${money(priceOf(m,i))}</b></td>`).join('')}</tr></tbody></table>`}</div><div class="sec"><div class="sec-t">当前可用状态</div>${m.available===true?st('good','存在可调度线路'):m.available===false?st('off','当前没有可用线路'):st('off','以实际请求调度为准')}<p class="hint">网关按照配置和请求能力选择线路；是否重试取决于发送状态及上游协议。</p></div><div class="sec"><div class="sec-t">我的用量（当前统计范围）</div><div class="mgrid"><div><span class="sub">请求数</span><b>${usage.n}</b></div><div><span class="sub">花费</span><b>${money(usage.cost)}</b></div><div><span class="sub">token</span><b>${tok(tokAll(tk))}</b></div><div><span class="sub">成功率</span><b>${usage.n?(usage.ok/usage.n*100).toFixed(1)+'%':'—'}</b></div></div><button class="btn sm" data-act="drill" data-q="${h(m.name)}">查看调用日志</button></div><div class="sec"><a class="btn" href="#/user/setup">查看接入指南</a><button class="btn" data-act="copy" data-copy="${h(m.name)}">复制模型名</button></div></div></div>`};
}
PAGES['user/models']=publicModelsPage;

playView=()=>{
  if(!S.playMeta)return `<div class="empty">${S.playing?'正在连接上游…':'发送请求后，实时输出和实际结算结果会显示在这里。'}</div>`;
  const m=S.playMeta,adminDiag=S.role==='admin'&&m.error&&(m.upstreamError||m.errorCode||m.responseBody)
    ? `<div class="play-diag" data-testid="play-admin-error"><div class="play-diag-h"><b>上游原始错误 / 诊断（仅管理员可见）</b>${m.errorCode?`<span class="tag line mono">${h(m.errorCode)}</span>`:''}${m.upstreamStatus?`<span class="tag line mono">上游 HTTP ${h(String(m.upstreamStatus))}</span>`:''}${m.errorRule?`<span class="tag">命中规则：${h(m.errorRule)}</span>`:''}${m.id?`<span class="sp"></span><button type="button" class="btn sm ghost" data-act="openOv" data-t="log" data-id="${h(m.id)}">查看请求详情</button>`:''}</div>${m.upstreamError?`<pre>${h(m.upstreamError)}</pre>`:''}${m.responseBody?`<details><summary>查看脱敏上游响应正文</summary><pre>${h(JSON.stringify(m.responseBody,null,2))}</pre></details>`:''}</div>`
    : '';
  return `<div class="play-out"><div class="play-meta"><div><span class="sub small">请求</span><b class="mono">${h(m.id||'建立中')}</b></div><div><span class="sub small">状态</span><b>${h(m.status||'进行中')}</b></div><div><span class="sub small">渠道</span><b>${h(m.channel||'等待调度结果')}</b></div><div><span class="sub small">首字</span><b>${dur(m.ttfb)}</b></div><div><span class="sub small">总耗时</span><b>${dur(m.total)}</b></div><div><span class="sub small">${m.image?'生成图片':'输入 / 输出'}</span><b>${m.image?((m.images??'—')+' 张'):(m.tin??'—')+' / '+(m.tout??'—')+' token'}</b></div><div><span class="sub small">实际扣费</span><b>${m.cost==null?'结算中':'$'+m.cost.toFixed(6)}</b></div></div><pre class="play-text ${m.image?'image-summary':''}" data-testid="play-output">${h(S.playOut)}${S.playing?'<span class="caret"></span>':''}</pre>${playImageGallery()}${m.error?`<div class="note" role="alert">${ic('alert')}<span>${h(m.error)}</span></div>`:''}${adminDiag}${m.uncertain?'<div class="note">执行结果或用量尚待核查，实际扣费以本次结算记录为准。</div>':''}${m.free?'<div class="note">本次按零价规格或分组倍率结算，实际扣费为 $0。</div>':''}</div>`;
};
function drawPlay(){const node=$('#play-out');if(node){node.innerHTML=playView();if(typeof I18N!=='undefined')I18N.apply(node);}}
ACT.playImageJSON=()=>{
  if(S.playRequestMode==='json'||S.playing)return;
  const prompt=S.playPrompt;try{
    if(!S.playPrompt.trim())S.playPrompt='画一片绿色叶子';
    const body=playPayload();
    for(const key of ['protocol','user_id','client','channel_id','user_agent','extra_headers'])delete body[key];
    S.playRequestJSON=JSON.stringify(body,null,2);S.playRequestMode='json';
  }finally{S.playPrompt=prompt;}
  render();
};
ACT.playImageForm=()=>{if(!S.playing){S.playRequestMode='form';S.playRequestJSON='';render();}};
function playControls(body){
  if(S.role!=='admin')return body;
  body.user_id=S.playUser||ME;body.client=S.playClient==='auto'?'auto':S.playClient;if(S.playCh!=='auto')body.channel_id=S.playCh;
  if(S.playClient==='custom')body.user_agent=S.playUA;body.extra_headers={};
  for(const line of S.playHeaders.split('\n').map(x=>x.trim()).filter(Boolean)){const colon=line.indexOf(':');if(colon<1)throw new Error('附加头须为 Header: Value');const key=line.slice(0,colon).trim().toLowerCase();if(!['anthropic-beta','anthropic-version','openai-beta','x-session-id'].includes(key))throw new Error(`不允许覆盖请求头 ${key}`);body.extra_headers[key]=line.slice(colon+1).trim();}
  return body;
}
function playPayload(){
  if(!S.playModel)throw new Error('请先配置模型与路由');
  const selected=MODELS.find(m=>m.name===S.playModel),image=S.playMode==='image'?imagePlayConfig(selected):null;
  if(simpleImageConfig(image)&&S.playRequestMode==='json'){
    let body;try{body=JSON.parse(S.playRequestJSON);}catch{throw new Error('请求 JSON 格式无效');}
    if(!body||typeof body!=='object'||Array.isArray(body))throw new Error('请求 JSON 须为对象');
    for(const key of ['protocol','user_id','client','channel_id','user_agent','extra_headers'])if(Object.hasOwn(body,key))throw new Error(`${key} 请通过页面选择，不能放在请求 JSON 中`);
    if(body.model&&body.model!==S.playModel)throw new Error('JSON 中的模型须与页面选择一致');
    if(body.stream!=null&&body.stream!==false)throw new Error('生图只支持非流式请求');
    body.model=S.playModel;body.stream=false;
    body.protocol=image.provider==='gemini'?'gemini':image.responses?'responses':body.images?'image_edits':'images';
    return playControls(body);
  }
  if(!S.playPrompt.trim())throw new Error('请输入提示词');
  if(S.playMode==='image'&&!image)throw new Error('请先配置生图模型及图片价格');
  const history=S.playContinue?S.playImageConversation:null;
  if(S.playContinue&&(!image?.conversation||!imageConversationMatches(history)))throw new Error('图片对话已失效，请新建对话');
  if(history&&history.turn>=image.conversation.max_turns)throw new Error('已达到轮数上限，请新建图片对话');
  const editing=!!image&&(!!history||S.playImageOperation==='edit');
  if(editing&&(!image.editing||!history&&!S.playInputFiles?.length))throw new Error('请选择已开启编辑的模型并上传参考图');
  if(S.playUploading)throw new Error('请等待图片读取完成');
  const protocol=image?(image.provider==='openai'?(image.responses?'responses':editing?'image_edits':'images'):'gemini'):S.playProtocol||'chat',stream=image?false:S.playStream!=='off',max=Math.min(1024,selected?.raw.config?.max_output_tokens||1024);
  const body={protocol,model:S.playModel,stream};
  if(image){
    const variant=image.variants[simpleImageConfig(image)?0:Number(S.playImageVariant||0)];if(!variant)throw new Error('请选择已配置的图片规格');
    if(protocol==='responses'){
      body.input=[{role:'user',content:[{type:'input_text',text:S.playPrompt}]}];
      if(editing&&!history)body.input[0].content.push(...S.playInputFiles.map(file=>({type:'input_image',image_url:file.data})));
      body.tools=[simpleImageConfig(image)?{...(history?.tool||{type:'image_generation'}),action:editing?'edit':'generate'}:{type:'image_generation',model:image.responses.tool_model,size:variant.size,quality:variant.quality,action:editing?'edit':'generate'}];
      body.tool_choice={type:'image_generation'};body.max_tool_calls=1;body.parallel_tool_calls=false;if(simpleImageConfig(image))body.store=true;
      if(history)body.previous_response_id=history.responseId;
    }else if(['images','image_edits'].includes(protocol)){
      Object.assign(body,{prompt:S.playPrompt,n:num(S.playImageCount||'1','图片张数',1,image.max_images),...(simpleImageConfig(image)?{}:{size:variant.size,quality:variant.quality})});
      if(editing){body.images=S.playInputFiles.map(file=>({image_url:file.data}));if(S.playMask)body.mask={image_url:S.playMask.data};}
    }else{
      const content={role:'user',parts:[{text:S.playPrompt}]};
      if(editing&&!history)content.parts.push(...S.playInputFiles.map(file=>({inlineData:{mimeType:file.mimeType,data:file.data.split(',')[1]}})));
      body.contents=[...(history?.contents||[]),content];
      body.generationConfig=simpleImageConfig(image)?(history?.generationConfig||{responseModalities:['TEXT','IMAGE']}):{responseModalities:['TEXT','IMAGE'],imageConfig:{imageSize:variant.size,aspectRatio:variant.aspect_ratio}};
      const parts=body.contents.flatMap(c=>c.parts).filter(p=>p.inlineData);
      if(parts.length>(image.editing?.max_input_images||0)&&history)throw new Error('对话图片数已达到上限，请新建对话');
      if(parts.some(p=>p.inlineData.data.length>Math.ceil(5*1024*1024/3)*4)||JSON.stringify(body).length>24*1024*1024)throw new Error('对话图片超过输入大小限制，请下载并压缩后新建对话');
    }
  }
  else if(protocol==='responses'){body.input=S.playPrompt;body.max_output_tokens=max;if(S.playSys)body.instructions=S.playSys;}
  else if(protocol==='gemini'){body.contents=[{role:'user',parts:[{text:S.playPrompt}]}];body.generationConfig={maxOutputTokens:max};if(S.playSys)body.systemInstruction={parts:[{text:S.playSys}]};}
  else{body.messages=[{role:'user',content:S.playPrompt}];body.max_tokens=max;if(S.playSys){if(protocol==='messages')body.system=S.playSys;else body.messages.unshift({role:'system',content:S.playSys});}if(protocol==='chat'&&stream)body.stream_options={include_usage:true};}
  return playControls(body);
}
function appendStreamEvent(event){
  const data=event.split('\n').filter(line=>line.startsWith('data:')).map(line=>line.slice(5).trimStart()).join('\n');
  if(!data||data==='[DONE]')return;
  let value;try{value=JSON.parse(data);}catch(_){throw new Error('上游返回了无法解析的流式事件');}
  if(value.error)throw new Error(value.error.message||value.error.type||'上游流式响应失败');
  const text=value.choices?.[0]?.delta?.content??(value.type==='response.output_text.delta'?value.delta:null)??value.delta?.text??value.candidates?.[0]?.content?.parts?.filter(p=>p.text).map(p=>p.text).join('');
  if(typeof text==='string')S.playOut+=text;
  if(value.choices?.[0]?.delta?.tool_calls)S.playOut+='\n[工具调用] '+JSON.stringify(value.choices[0].delta.tool_calls);
  if(value.type==='response.function_call_arguments.delta')S.playOut+='\n[工具参数] '+value.delta;
  if(value.type==='content_block_start'&&value.content_block?.type==='tool_use')S.playOut+='\n[工具调用] '+value.content_block.name;
  if(value.delta?.type==='input_json_delta')S.playOut+=value.delta.partial_json;
}
async function settlePlay(id,current=()=>true){
  if(!id)return;
  for(let i=0;i<12;i++){
    if(!current())return;
    const result=await API.get(logDetailPath(id));if(!current())return;
    const r=result.item,u=(r.usage?.tokens||r.usage),attempt=result.attempts?.at(-1),admin=S.role==='admin';
    if(imageConversationMatches(S.playImageConversation)&&r.price_snapshot?.image?.turn)S.playImageConversation.turn=r.price_snapshot.image.turn;
    const adminMeta=admin?{upstreamError:r.metadata?.upstream_error||'',upstreamStatus:r.metadata?.upstream_status??attempt?.status_code??null,errorCode:r.error_code||attempt?.error_code||'',errorRule:r.metadata?.error_rule_name||'',responseBody:r.metadata?.response_body??null}:{};
    S.playMeta={...S.playMeta,id:r.id||S.playMeta?.id,status:r.status,ttfb:(r.ttfb_ms||0)/1000,total:(r.elapsed_ms||0)/1000,cost:D.dollars(r.billed_micros),tin:u?.input_tokens,tout:u?.output_tokens,channel:admin?(attempt?chName(attempt.channel_id):'未转发'):'自动调度',image:r.price_snapshot?.billing_mode==='per_image',images:r.usage?.images,uncertain:r.status==='uncertain'||r.usage?.requires_review,free:r.price_snapshot?.billing_mode==='per_image'?(r.price_snapshot.image?.price_micros===0||r.price_snapshot.rate_ppm===0):!!r.price_snapshot?.prices&&(!r.price_snapshot.prices.input&&!r.price_snapshot.prices.output||r.price_snapshot.rate_ppm===0),...adminMeta};drawPlay();
    if(!['reserved','streaming'].includes(r.status))return;
    await new Promise(resolve=>setTimeout(resolve,250));
  }
}
Object.assign(ACT,{
  async playRun(){
    const body=playPayload(),generation=++UI.playGeneration,account=API.user?.id;
    const targetUser=S.playUser,targetChannel=S.playCh;
    const current=()=>generation===UI.playGeneration&&account===API.user?.id&&body.model===S.playModel&&targetUser===S.playUser&&targetChannel===S.playCh;
    const controller=new AbortController();
    clearPlayImages();UI.stream=controller;S.playOut='';S.playMeta={status:'连接中',image:S.playMode==='image'};S.playing=true;render();
    const start=performance.now();let id;
    try{
      const response=await API.request('/api/play',{method:'POST',body,raw:true,signal:controller.signal});
      if(!current())return;
      id=response.headers.get('x-request-id');S.playMeta.id=id;S.playMeta.status='接收中';
      if(body.stream){
        const reader=response.body.getReader(),decoder=new TextDecoder();let buffer='';
        while(true){
          const {done,value}=await reader.read();if(!current()){await reader.cancel();return;}
          if(done){buffer+=decoder.decode();break;}
          if(!S.playMeta.ttfb)S.playMeta.ttfb=(performance.now()-start)/1000;
          buffer=(buffer+decoder.decode(value,{stream:true})).replace(/\r\n/g,'\n');let end;
          while((end=buffer.indexOf('\n\n'))>=0){appendStreamEvent(buffer.slice(0,end));buffer=buffer.slice(end+2);}
          S.playMeta.total=(performance.now()-start)/1000;drawPlay();
        }
        if(buffer.trim())appendStreamEvent(buffer);
      }else{
        const value=await response.json();if(!current())return;
        if(value.error)throw new Error(value.error.message||'上游返回错误');
        const imageCount=acceptPlayImages(value,body.model);
        if(imageCount)acceptImageConversation(value,body);
        S.playOut=imageCount?`已生成 ${imageCount} 张图片。`:value.choices?.[0]?.message?.content||value.output?.flatMap(v=>v.content||[]).filter(v=>v.type==='output_text').map(v=>v.text).join('')||value.content?.filter(v=>v.type==='text').map(v=>v.text).join('')||value.candidates?.[0]?.content?.parts?.filter(p=>p.text).map(p=>p.text).join('')||JSON.stringify(value,null,2);
      }
    }catch(error){
      if(current()){id=id||error.requestId;if(id&&!S.playMeta.id)S.playMeta.id=id;controller.abort();S.playMeta.error=error.name==='AbortError'?'请求已停止，正在核对结算。':ferror(error);}
    }finally{
      if(current()){
        S.playMeta.total=(performance.now()-start)/1000;
        try{await settlePlay(id,current);}catch(error){if(current())S.playMeta.error=`${S.playMeta.error||''} 结算查询失败：${ferror(error)}`;}
        if(current()){try{await redrawData();}finally{if(current()){S.playing=false;UI.stream=null;render();}}}
      }
    }
  },
  playStop(){UI.stream?.abort();},
  playClear(){resetPlayContext();S.playImageOperation='generate';render();},
});

function displayDateIso(date){
  const offset=D.settings.site?.timezone==='UTC'?0:8;
  return new Date(Date.UTC(date.getFullYear(),date.getMonth(),date.getDate(),date.getHours()-offset,date.getMinutes(),date.getSeconds(),date.getMilliseconds())).toISOString();
}
function modelTotals(name,key){const row=periodStats(key).models?.find(r=>r.model===name)||{};return {cost:D.dollars(row.billed_micros),req:Number(row.requests||0),tok:tokAll(statTokens(row))};}
async function startRelay(){
  $('#app').innerHTML='<main class="login-wrap"><div class="card card-b">正在连接服务…</div></main>';
  try{await API.identify();await window.relayNavigate();}
  catch(error){API.user=null;API.csrf=null;loginScreen(error.status===401?'':`连接服务失败：${ferror(error)}`);}
}

OV.notifications=()=>({kind:'modal',title:'通知',body:`<div class="ov-b pad stack">${D.notifications.items.length?D.notifications.items.map(n=>`<article class="notification"><div class="bar"><span class="tag ${n.seen_at?'line':''}">${n.seen_at?'已读':'未读'}</span><time class="sub small">${h(D.time(n.created_at))}</time></div><p>${h(n.body)}</p>${n.seen_at?'':`<button class="btn sm" data-act="notificationSeen" data-id="${n.id}">标记已读</button>`}</article>`).join(''):'<div class="empty">暂无通知</div>'}${D.notifications.total>20?'<div class="hint">显示最近 20 条通知。</div>':''}</div>`,foot:'<button class="btn" data-act="notifications">刷新</button><button class="btn primary" data-act="closeOv">关闭</button>'});
ACT.notifications=async()=>{D.notifications=await API.get('/api/notifications?limit=20');S.ov={type:'notifications'};render();renderOverlay(true);};
ACT.notificationSeen=async el=>{const {item}=await API.post(pathId('notifications',el.dataset.id)+'/seen');const previous=D.notifications.items.find(n=>n.id===item.id);if(previous&&!previous.seen_at)D.notifications.unread=Math.max(0,D.notifications.unread-1);D.notifications.items=D.notifications.items.map(n=>n.id===item.id?item:n);render();renderOverlay();};

function periodStats(key){return D.periods[key||'all']||{};}
function statTokens(row={}){return {tin:Number(row.input_tokens||0),tout:Number(row.output_tokens||0),tcache:Number(row.cache_read_tokens||0),tcw:Number(row.cache_write_tokens||0),treason:Number(row.reasoning_tokens||0)};}
function statUsage(row={}){const tok=statTokens(row);return {n:Number(row.requests||0),ok:Number(row.succeeded||0),cost:D.dollars(row.billed_micros),up:D.dollars(row.cost_micros),tok,ttfb:row.ttfb_ms==null?null:Number(row.ttfb_ms)/1000,tps:Number(row.avg_tps||0),cacheRate:cacheRate(tok)};}
async function refreshModelHealth(){
  const generation=UI.generation,navigation=UI.navigation,role=S.role,userId=API.user?.id;
  if(!userId)return false;
  const current=()=>generation===UI.generation&&navigation===UI.navigation&&API.user?.id===userId&&S.role===role;
  const errorPrefix='模型健康状态: ';
  try{
    const scope=role==='admin'&&API.user.role==='admin'?'':'&mode=mine';
    const stats=await API.get('/api/stats?days=1'+scope);
    if(!current())return false;
    if(!Array.isArray(stats.model_health_hourly))throw new Error('统计响应缺少模型健康数据');
    D.stats={...D.stats,model_health_hourly:stats.model_health_hourly};
    applyModelHealth(stats.model_health_hourly);
    UI.errors=UI.errors.filter(message=>!message.startsWith(errorPrefix));
    return true;
  }catch(error){
    if(current())UI.errors=[...UI.errors.filter(message=>!message.startsWith(errorPrefix)),errorPrefix+ferror(error)];
    return false;
  }
}
function applyModelHealth(rows){
  const hourNow=Math.floor(Date.now()/3600000)*3600000;
  for(const name of Object.keys(MODEL_HEALTH))delete MODEL_HEALTH[name];
  const mhRows=new Map(rows.map(r=>[r.model+'|'+(+new Date(r.hour)),r]));
  const mhModels=new Set([...MODELS.map(m=>m.name),...rows.map(r=>r.model)]);
  for(const modelName of mhModels){MODEL_HEALTH[modelName]=Array.from({length:24},(_,i)=>{const from=hourNow-(23-i)*3600000,row=mhRows.get(modelName+'|'+from)||{},req=Number(row.requests||0),ok=Number(row.succeeded||0),fail=Number(row.failed||Math.max(0,req-ok));return {from,req,ok,fail,rate:req?ok/req*100:null,ttfb:row.ttfb_ms==null?null:Number(row.ttfb_ms)/1000};});}
}
async function loadStatistics(generation,userId){
  const end=new Date().toISOString(),scope=S.role==='admin'&&API.user.role==='admin'?{}:{mode:'mine'};
  const trend=drRange('trend'),duration=(trend.to||drMidnight(1))-trend.from;
  const start=new Date(Math.min(+drMidnight(-365),+trend.from-duration));
  const ranges={all:{from:start},month:{from:new Date(NOW.getFullYear(),NOW.getMonth(),1)}};
  for(const key of ['trend','channels','keys'])ranges[key]=drRange(key);
  const queries=new Map(),names=[];
  for(const [key,range] of Object.entries(ranges)){
    const query=new URLSearchParams({...scope,from:displayDateIso(range.from),to:range.to?displayDateIso(range.to):end}).toString();names.push([key,query]);
    if(!queries.has(query))queries.set(query,API.get('/api/stats?'+query));
  }
  const entries=[...queries.entries()],results=await Promise.allSettled(entries.map(([,job])=>job));
  if(generation!==UI.generation||API.user?.id!==userId)return false;
  const values=new Map();results.forEach((r,i)=>{values.set(entries[i][0],r.status==='fulfilled'?r.value:{});if(r.status==='rejected')UI.errors.push('统计: '+ferror(r.reason));});
  D.periods=Object.fromEntries(names.map(([key,query])=>[key,values.get(query)]));D.stats=D.periods.all;
  applyServerStatistics(start);return true;
}
function applyServerStatistics(start){
  const rows=new Map((D.stats.daily||[]).map(r=>[r.date,r])),daily=[],end=new Date(Math.max(+NOW,...['trend','channels','keys'].map(key=>+(drRange(key).to||NOW)-1)));
  for(let date=new Date(start);date<=end;date.setDate(date.getDate()+1)){
    const r=rows.get(ymd(date))||{},t=statTokens(r),req=Number(r.requests||0),ok=Number(r.succeeded||0),ttfbN=Number(r.ttfb_count||0),tpsN=Number(r.tps_count||0);
    daily.push({date:new Date(date),label:mmdd(date),dow:date.getDay(),...D.emptyTrends(),total:D.dollars(r.billed_micros),req,ok,...t,tok:tokAll(t),succ:req?ok/req*100:0,ttfb:Number(r.ttfb_ms||0)/1000,ttfbN,ttfbSum:Number(r.ttfb_ms||0)/1000*ttfbN,tps:Number(r.avg_tps||0),tpsN,tpsSum:Number(r.tps_sum||0),hours:Array.from({length:24},()=>({req:0,cost:0})),hour:Array(24).fill(0)});
  }
  const byDate=new Map(daily.map(d=>[ymd(d.date),d]));
  for(const row of D.stats.daily_models||[]){const day=byDate.get(row.date);if(day)day[D.family(row.model)]+=D.dollars(row.billed_micros);}
  D.replace(DAYS,daily);
  const hourNow=Math.floor(Date.now()/3600000)*3600000;
  const healthRows=new Map((D.stats.health_hourly||[]).map(r=>[r.channel_id+'|'+(+new Date(r.hour)),r]));
  for(const channel of CHANNELS){HEALTH[channel.id]=Array.from({length:24},(_,i)=>{const from=hourNow-(23-i)*3600000,row=healthRows.get(channel.id+'|'+from)||{};return {from,req:Number(row.requests||0),ok:Number(row.request_successes||0),probes:Number(row.probes||0),probeOk:Number(row.probe_successes||0),ttfb:row.ttfb_ms==null?null:Number(row.ttfb_ms)/1000};});}
  applyModelHealth(D.stats.model_health_hourly||[]);

  for(const user of USERS){const row=periodStats('month').users?.find(r=>r.user_id===user.id);user.month=row?D.dollars(row.billed_micros):user.id===ME&&S.role==='user'?D.dollars(periodStats('month').summary?.billed_micros):0;}
}
userStats=(id,key)=>{const data=periodStats(key),row=data.users?.find(r=>r.user_id===id)||(id===ME&&S.role==='user'?data.summary:null)||{};return {...statUsage(row),month:USERS.find(u=>u.id===id)?.month||0,conc:Number(row.active||0)};};
keyStats=(id,key)=>({...statUsage(periodStats(key).keys?.find(r=>r.api_key_id===id)),ips:[]});
chStats=(id,key)=>{const row=periodStats(key).channels?.find(r=>r.channel_id===id)||{},n=Number(row.attempts||0),ok=Number(row.succeeded||0),usage=statUsage(row);return {...usage,n,ok,err:n-ok,succ:n?ok/n*100:null,p95:row.p95_ms==null?null:Number(row.p95_ms)/1000,cost:D.dollars(row.cost_micros),conc:chan(id)?.concNow||0,byCode:[]};};
function aggregateLatencyCard(summary){
  if(!summary?.ttfb_count)return '<div class="empty">此范围没有可统计的延迟</div>';
  return `<div class="mgrid">${[['P50 首字','p50_ms'],['P95 首字','p95_ms'],['P99 首字','p99_ms'],['平均总耗时','elapsed_ms']].map(([label,key])=>`<div><span class="sub small">${label}</span><b>${summary[key]==null?'—':dur(Number(summary[key])/1000)}</b></div>`).join('')}</div>`;
}
heatGrid=()=>{const rows=periodStats('trend').heatmap||[],cells=Array.from({length:7},()=>Array(24).fill(0)),ramp=HEAT[prefs.theme==='dark'?'dark':'light'];for(const row of rows)cells[Number(row.weekday)%7][Number(row.hour)]=Number(row.requests);const max=Math.max(1,...cells.flat());return {note:'所选时间范围内，各星期与时段的请求总数',html:`<div class="heat"><table class="hm-tbl"><thead><tr><th></th>${Array.from({length:24},(_,i)=>`<th>${i%3?'':i}</th>`).join('')}</tr></thead><tbody>${cells.map((row,day)=>`<tr><th class="dow">周${'日一二三四五六'[day]}</th>${row.map((count,hour)=>`<td class="hm" style="background:${count?ramp[Math.min(7,Math.floor(count/max*7.99))]:'var(--wash)'};color:${count/max>.6?'#fff':'var(--ink)'}" title="周${'日一二三四五六'[day]} ${hour}:00 ${count} 次请求">${count||''}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`};};

OV.ann=o=>{const a=D.raw.announcements.find(a=>a.id===o.id)||{title:'',body:'',level:'info',audience:'all',pinned:false,enabled:true};return {kind:'modal',title:o.id==='new'?'发布公告':'编辑公告',body:`<form class="ov-b pad stack" data-form="annDo" id="ovf">${field('标题',`<input class="inp" name="title" value="${h(a.title)}" required maxlength="200" autofocus>`)}${field('内容',`<textarea class="inp ta" name="body" rows="5" maxlength="20000" required>${h(a.body)}</textarea>`)}<div class="fgrid">${field('级别',`<select class="sel" name="level"><option value="info" ${a.level==='info'?'selected':''}>普通</option><option value="warning" ${a.level==='warning'?'selected':''}>需要注意</option></select>`)}${field('面向',`<select class="sel" name="to"><option value="all" ${a.audience==='all'?'selected':''}>全部用户</option><option value="admin" ${a.audience==='admin'?'selected':''}>仅管理员</option></select>`)}${field('置顶',`<select class="sel" name="pinned"><option value="no" ${a.pinned?'':'selected'}>不置顶</option><option value="yes" ${a.pinned?'selected':''}>置顶</option></select>`)}${field('发布状态',`<select class="sel" name="enabled"><option value="true" ${a.enabled?'selected':''}>发布</option><option value="false" ${a.enabled?'':'selected'}>隐藏</option></select>`)}</div></form>`,foot:modalFoot()};};
ACT.annToggle=async el=>{const a=D.raw.announcements.find(a=>a.id===el.dataset.id);await mutation('公告状态已更新',()=>API.post(pathId('announcements',a.id),{title:a.title,body:a.body,level:a.level,audience:a.audience,pinned:a.pinned,enabled:!a.enabled}),{close:false});};
ACT.jobHistory=async el=>{const response=await API.get('/api/jobs');S.ov={type:'jobHistory',id:el.dataset.id,runs:response.runs.filter(r=>r.job_name===el.dataset.id)};renderOverlay(true);};
OV.jobHistory=o=>({kind:'modal wide',title:'任务执行记录',body:`<div class="ov-b pad"><p class="hint">显示最近 100 次全站执行中属于此任务的记录。</p>${o.runs.length?`<table class="tbl"><thead><tr><th>开始</th><th>结束</th><th>状态</th><th>结果</th></tr></thead><tbody>${o.runs.map(r=>`<tr><td class="mono">${h(D.time(r.started_at))}</td><td class="mono">${r.finished_at?h(D.time(r.finished_at)):'—'}</td><td>${st(r.status==='succeeded'?'good':r.status==='failed'?'critical':'off',r.status==='succeeded'?'成功':r.status==='failed'?'失败':'运行中')}</td><td>${h(r.result||'')}</td></tr>`).join('')}</tbody></table>`:'<div class="empty">暂无执行记录</div>'}</div>`,foot:'<button class="btn" data-act="closeOv">关闭</button>'});

function ownModelHealth(name){
  const hourNow=Math.floor(Date.now()/3600000)*3600000;
  return Array.from({length:24},(_,i)=>{const start=hourNow-(23-i)*3600000,rows=LOGS.filter(l=>l.model===name&&l.userId===ME&&new Date(l.raw.created_at)>=start&&new Date(l.raw.created_at)<start+3600000),ok=rows.filter(l=>l.status==='succeeded'),withLatency=rows.filter(l=>l.raw.ttfb_ms!=null);return {req:rows.length,ok:ok.length,probes:0,probeOk:0,n:rows.length,rate:rows.length?ok.length/rows.length*100:null,ttfb:withLatency.length?avg(withLatency,l=>l.ttfb):null};});
}
startRelay();
