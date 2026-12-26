const vm=require('node:vm'),fs=require('node:fs'),assert=require('node:assert/strict');
const element=()=>({innerHTML:'',textContent:'',dataset:{},style:{setProperty(){}},classList:{add(){},remove(){},toggle(){}},querySelector(){return null},querySelectorAll(){return []},addEventListener(){},append(){},appendChild(){},remove(){},setAttribute(){},focus(){},getBoundingClientRect(){return {width:100,height:100}},insertAdjacentHTML(){}});
function frontendVM(){
 const elements=new Map(['#app','#overlay','#tip','#toasts','#bg','#batchbar'].map(k=>[k,element()]));
 const sandbox={console,URL,URLSearchParams,Headers,Blob,ArrayBuffer,TextDecoder,AbortController,Event,Intl,Date,Math,Set,Map,BigInt,structuredClone,performance,crypto:require('node:crypto').webcrypto,setTimeout,clearTimeout,setInterval,clearInterval,requestAnimationFrame(){},location:{origin:'http://localhost:3000',hash:''},history:{replaceState(){}},navigator:{},localStorage:{getItem(){return null},setItem(){}},matchMedia(){return {matches:false}},innerWidth:1200,innerHeight:900,document:{querySelector(s){return elements.get(s)||null},querySelectorAll(){return []},addEventListener(){},createElement:element,documentElement:element(),body:element()}};
 sandbox.window=sandbox;sandbox.addEventListener=()=>{};sandbox.scrollTo=()=>{};
 vm.createContext(sandbox);
 for(const file of ['i18n.js','api.js','data.js','app.js','boot.js'])vm.runInContext(fs.readFileSync(file,'utf8').replace(/\nstartRelay\(\);\s*$/,''),sandbox,{filename:file});
 return {sandbox,elements,run:source=>vm.runInContext(source,sandbox)};
}
const {sandbox,run}=frontendVM();
const nativeCrypto=sandbox.crypto;
sandbox.crypto={getRandomValues:bytes=>nativeCrypto.getRandomValues(bytes)};
const httpIds=Array.from({length:32},()=>run('newUuid()'));
assert(httpIds.every(id=>/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(id)));
assert.equal(new Set(httpIds).size,httpIds.length);
sandbox.crypto=nativeCrypto;
run(`API.user={id:'user-1',name:'Admin',email:'admin@example.test',role:'admin',enabled:true,concurrency:3,balance_micros:0,reserved_micros:0,budget_micros:0,notify_below_micros:0};D.raw.users=[API.user];D.rebuild();aggregateActualData();hydrateSettings();`);
let failures=0;
for(const key of run('Object.keys(PAGES)')){
 try{const html=run(`S.role=${JSON.stringify(key.split('/')[0])};S.page=${JSON.stringify(key.split('/')[1])};pageHtml(PAGES[${JSON.stringify(key)}]());`);assert(!/(?:NaN|Infinity|undefined)/.test(html),`invalid visible value ${html.match(/.{0,80}(?:NaN|Infinity|undefined).{0,80}/)?.[0]}`);console.log('PASS empty',key);}catch(e){failures++;console.log('FAIL empty',key,e.stack);}
}
for(const type of ['user','newKey','channel','proxy','group','ann','rule','err','job','model']){
 try{const html=run(`S.role='admin';openOv(${JSON.stringify(type)},'new');JSON.stringify(OV[${JSON.stringify(type)}](S.ov));`);assert(!/(?:NaN|Infinity|undefined)/.test(html));console.log('PASS overlay',type);}catch(e){failures++;console.log('FAIL overlay',type,e.message);}
}
assert.equal(run("micros('1.000001')"),1000001);assert.equal(run("micros('-0.000001','金额',true)"),-1);
assert.equal(run('topupDollars(1)'), '$0.000001');
assert.equal(run('topupDollars(10000000000000000001n)'), '$10,000,000,000,000.000001');
assert.equal(run("safeBackgroundUrl('javascript:alert(1)')"),null);
assert.equal(run("safeBackgroundUrl('https://user:password@example.test/a')"),null);
assert.equal(run("safeBackgroundUrl('//evil.test/a')"),null);
assert.equal(run("periodKpi([{req:100,ok:90,cost:0,tok:0,ttfbN:100,ttfbSum:100,tpsN:0,tpsSum:0},{req:1,ok:1,cost:0,tok:0,ttfbN:1,ttfbSum:10,tpsN:0,tpsSum:0}],[]).c.succ"),91/101*100);
console.log('Frontend lightweight failures:',failures);process.exitCode=failures?1:0;
run(`
D.raw.groups=[{id:'group-1',name:'default',rate_ppm:1000000,note:'',spent_30d_micros:12345}];
D.raw.users[0].balance_micros=10000000;
D.raw.keys=[{id:'key-1',user_id:'user-1',name:'Development',prefix:'sk-test',tail:'test',model_patterns:['*'],allowed_ips:[],used_micros:12345,quota_micros:1000000,concurrency:3,rpm:60,enabled:true,created_at:new Date().toISOString()}];
D.raw.channels=[{id:'channel-1',name:'Local fixture',protocol:'openai',base_url:'http://localhost:19000/v1',enabled:true,status:'ok',created_at:new Date().toISOString(),config:{available_models:['test-model']},keys:[{id:'upkey-1',tail:'test',enabled:true}]}];
D.raw.models=[{name:'test-model',group_id:'group-1',group_name:'default',enabled:true,available:true,prices:{input:1000000,output:2000000,cache_read:100000,cache_write:1000000},capabilities:['stream','tools'],config:{vendor:'other',description:'Test model',max_output_tokens:1024},routes:[[{channel_id:'channel-1',weight:100,upstream_model:'test-model'}]]}];
D.raw.logs=[{id:'request-1',user_id:'user-1',api_key_id:'key-1',model:'test-model',protocol:'chat',stream:true,status:'succeeded',created_at:new Date().toISOString(),finished_at:new Date().toISOString(),usage:{tokens:{input_tokens:10,output_tokens:20,cache_read_tokens:5,cache_write_tokens:3}},billed_micros:54,cost_micros:40,elapsed_ms:1200,ttfb_ms:200,price_snapshot:{prices:{input:1000000,output:2000000,cache_read:100000,cache_write:1000000},rate_ppm:1000000,group_id:'group-1'},attempts:[{id:'attempt-1',channel_id:'channel-1',status_code:200,elapsed_ms:1200,cost_micros:40,created_at:new Date().toISOString(),finished_at:new Date().toISOString()}]}];
D.raw.jobs=[{name:'health-abcd',config:{kind:'channel_health'},enabled:true,every_seconds:300,last_run:{status:'succeeded',result:'Probe completed',started_at:new Date().toISOString()},next_run_at:new Date().toISOString()}];
D.raw.rules=[{id:'error-rule',category:'error',name:'Error rule',enabled:true,hits:1,config:{mode:'status',pattern:'429',reply:'Try later',keep_id:true}}];
D.errorHistory=[{id:'error-1',request_id:'request-1',status_code:429,rule_name:'Error rule',original_redacted:'Rate limited',client_text:'Try later',created_at:new Date().toISOString()}];
D.notifications={items:[{id:'notification-1',body:'Balance reminder',created_at:new Date().toISOString()}],unread:1,total:1};
D.rebuild();aggregateActualData();
const fixtureUsage={requests:1,succeeded:1,billed_micros:54,cost_micros:40,input_tokens:10,output_tokens:20,cache_read_tokens:5,cache_write_tokens:3,ttfb_ms:200,ttfb_count:1,avg_tps:20,tps_count:1,tps_sum:20,elapsed_ms:1200,p50_ms:200,p95_ms:200,p99_ms:200};
const fixtureStats={summary:fixtureUsage,daily:[{date:ymd(NOW),...fixtureUsage}],daily_models:[{date:ymd(NOW),model:'test-model',billed_micros:54}],models:[{model:'test-model',...fixtureUsage}],keys:[{api_key_id:'key-1',...fixtureUsage}],users:[{user_id:'user-1',...fixtureUsage}],channels:[{channel_id:'channel-1',attempts:1,...fixtureUsage}],health_hourly:[{channel_id:'channel-1',hour:new Date(Math.floor(Date.now()/3600000)*3600000).toISOString(),requests:1,request_successes:1,probes:2,probe_successes:2,ttfb_ms:200}],heatmap:[{weekday:1,hour:12,requests:1,billed_micros:54}],errors:[]};
D.stats=fixtureStats;D.periods={all:fixtureStats,trend:fixtureStats,channels:fixtureStats,keys:fixtureStats,month:fixtureStats};
applyServerStatistics(drMidnight(-365));hydrateSettings();S.model='test-model';S.umodel='test-model';S.playModel='test-model';S.playUser='user-1';S.cfgKey='key-1';
`);
for(const key of run('Object.keys(PAGES)')){
 try{const html=run(`S.role=${JSON.stringify(key.split('/')[0])};S.page=${JSON.stringify(key.split('/')[1])};pageHtml(PAGES[${JSON.stringify(key)}]());`);assert(!/(?:NaN|Infinity|undefined)/.test(html),`invalid visible value ${html.match(/.{0,80}(?:NaN|Infinity|undefined).{0,80}/)?.[0]}`);
 for(const match of html.matchAll(/data-act="([^"]+)"/g))assert(run(`typeof ACT[${JSON.stringify(match[1])}]==='function'`),'missing action '+match[1]);
 console.log('PASS fixture',key);}catch(e){failures++;console.log('FAIL fixture',key,e.message);}
}
for(const [type,id] of [['channel','channel-1'],['model','test-model'],['user','user-1'],['log','request-1'],['err','error-rule'],['group','default'],['notifications',null]]){
 try{const html=run(`S.role='admin';openOv(${JSON.stringify(type)},${JSON.stringify(id)});JSON.stringify(OV[${JSON.stringify(type)}](S.ov));`);assert(!/(?:NaN|Infinity|undefined)/.test(html),html.match(/.{0,80}(?:NaN|Infinity|undefined).{0,80}/)?.[0]);console.log('PASS populated overlay',type);}catch(e){failures++;console.log('FAIL populated overlay',type,e.stack);}
}
assert.equal(run("modelTotals('test-model','trend').tok"),38);
assert.equal(run("S.role='user';JSON.stringify(playPayload()).includes('extra_headers')"),false);
assert.equal(run("S.role='user';JSON.stringify(playPayload()).includes('user_id')"),false);
console.log('Frontend total lightweight failures:',failures);process.exitCode=failures?1:0;
// Configurable categories regroup historical costs; first match wins, unmatched
// totals remain visible, labels are escaped, and series keys cannot overwrite KPIs.
run(`D.settings.statistics={trend_categories:[{id:'req',name:'<b>Custom</b>',patterns:['TEST-*'],color:'#123abc'},{id:'all',name:'Catch all',patterns:['*'],color:'#abcdef'}],other_label:'Remainder',other_color:'#888888'};D.rebuild();applyServerStatistics(drMidnight(-1));S.role='admin';S.page='stats';`);
assert.equal(run("D.family('test-model')"),'trend_req');
assert.equal(run("D.family('unknown')"),'trend_all');
assert.equal(run("DAYS.at(-1).req"),1);
assert.equal(run("DAYS.at(-1).trend_req"),0.000054);
assert(run("pStats().body").includes('&lt;b&gt;Custom&lt;/b&gt;'));
assert(!run("pStats().body").includes('<b>Custom</b>'));
assert.equal(run("modelPatternMatches('gpt-?.*','GPT-4.1')"),true);
assert.equal(run("modelPatternMatches('gpt','gpt-other')"),false);
run(`D.settings.statistics.trend_categories=[];D.rebuild();applyServerStatistics(drMidnight(-1));`);
assert.equal(run("DAYS.at(-1).trend_other"),0.000054);
assert(!/(NaN|Infinity|undefined)/.test(run('pStats().body')));
console.log('PASS configurable category matching, escaping and historical totals');
// A model whose input and output prices are both zero bills nothing, so the
// form must not save one unless the administrator marks it as free on purpose.
const priceGuard=(async()=>{
 run(`globalThis.__posted=[];globalThis.FormData=class{getAll(){return ['stream'];}};mutation=async(message,operation)=>operation();API.post=async(path,body)=>{__posted.push({path,body});return {};};
 globalThis.__modelForm=(prices,free)=>{const values={name:'priced-model',group_id:'group-1',enabled:'true',vendor:'other',description:'',concurrency:'100',context_window:'128000',max_output_tokens:'4096',channel_id:'',...prices};
  return {elements:{namedItem:name=>name==='free_ok'?{checked:free,value:'yes'}:name in values?{value:values[name]}:null}};};`);
 const save=(prices,free)=>run(`S.role='admin';S.ov={type:'model',id:'new'};FORM.modelDo(__modelForm(${JSON.stringify(prices)},${free}))`);
 const zero={input:'0',output:'0',cache_read:'0',cache_write:'0'};
 await assert.rejects(save(zero,false),/免费模型/);
 assert.equal(run('__posted.length'),0,'a zero-price model must not be saved silently');
 await save(zero,true);
 assert.deepEqual(JSON.parse(run('JSON.stringify(__posted[0].body.prices)')),{input:0,output:0,cache_read:0,cache_write:0});
 await save({input:'2.5',output:'10',cache_read:'0',cache_write:'0'},false);
 assert.deepEqual(JSON.parse(run('JSON.stringify(__posted[1].body.prices)')),{input:2500000,output:10000000,cache_read:0,cache_write:0});
 // Channel forms inherit the global idle timeout instead of pinning 60 seconds.
 assert(!fs.readFileSync('boot.js','utf8').includes('idle_seconds??60'));
 console.log('PASS zero-price models need explicit confirmation and prices keep their unit');
})().catch(error=>{console.error('FAIL model price guard',error);process.exitCode=1;});
// The bundled price catalog pre-fills the model form. It must fill only what
// the administrator has not typed, never leave another model's prices behind,
// and never change a saved model unless asked to.
priceGuard.then(async()=>{
 run(`globalThis.__priceForm=(mode,values={})=>{const els={},nodes={status:{innerHTML:''},apply:{hidden:true}};
  const f={dataset:{form:'modelDo',priceMode:mode},nodes,elements:{namedItem:n=>n in els?els[n]:null},querySelector:q=>q==='[data-price-status]'?nodes.status:q==='[data-price-apply]'?nodes.apply:null};
  for(const [k,v] of Object.entries({name:'',upstream_model:'',channel_id:'',input:'0',output:'0',cache_read:'0',cache_write:'0',group_id:'group-1',enabled:'true',vendor:'other',description:'',concurrency:'100',context_window:'128000',max_output_tokens:'4096',default_output_tokens:'',...values}))els[k]={value:v,dataset:['input','output','cache_read','cache_write'].includes(k)?{priceField:k}:['context_window','max_output_tokens','default_output_tokens'].includes(k)?{limitField:k}:['name','upstream_model'].includes(k)?{priceKey:''}:{},closest:()=>f};
  els.free_ok={checked:false,value:'yes'};return f;};
  globalThis.__type=(f,name,value)=>{const el=f.elements.namedItem(name);el.value=value;window.relayInput(el);};
  globalThis.__prices=f=>['input','output','cache_read','cache_write'].map(k=>f.elements.namedItem(k).value);
  D.catalog={source:{name:'fixture-source',url:'https://example.test',license:'MIT'},generated_at:'2026-01-02',items:[
   {name:'Alpha-Chat',vendor:'acme',prices:{input:2500000,output:10000000,cache_read:1250000,cache_write:3125000},context_window:1000000,max_output_tokens:128000},
   {name:'alpha-chat-mini',vendor:'acme',prices:{input:150000,output:600000},surcharges:['context','reasoning','<i>x</i>']},
   {name:'beta-pro',vendor:'beta',prices:{input:3000000,output:15000000,cache_read:300000},context_window:32000,max_output_tokens:4000}]};
  globalThis.__limits=f=>['context_window','max_output_tokens','default_output_tokens'].map(k=>f.elements.namedItem(k).value);`);
 const limits=()=>JSON.parse(run('JSON.stringify(__limits(__f))'));
 const shown=()=>JSON.parse(run('JSON.stringify(__prices(__f))'));
 const match=name=>JSON.parse(run(`JSON.stringify((m=>m&&[m.item.name,m.exact])(catalogMatch(${JSON.stringify(name)})))`));
 assert.deepEqual(match('alpha-chat'),['Alpha-Chat',true]);
 assert.deepEqual(match('ALPHA-CHAT'),['Alpha-Chat',true]);
 assert.deepEqual(match('acme/alpha-chat'),['Alpha-Chat',false]);
 assert.deepEqual(match('beta-pro-2026-01-31'),['beta-pro',false]);
 assert.deepEqual(match('beta-pro-20260131'),['beta-pro',false]);
 assert.deepEqual(match('router/acme/beta-pro-latest'),['beta-pro',false]);
 // Deterministic only: a shared prefix or an extra suffix is a different model.
 for(const name of ['alpha','alpha-chat-max','alpha-chat-mini-high','beta-pro-2','beta-pro-v2-latest-x','','   ','/'])assert.equal(match(name),null,name);

 // Creating: typing a known name fills all four prices in display dollars.
 run(`globalThis.__f=__priceForm('new');__type(__f,'name','alpha-chat');`);
 assert.deepEqual(shown(),['2.5','10','1.25','3.125']);
 // Vendor limits arrive with the prices; the default output limit stays modest
 // so requests without a stated limit do not reserve the model maximum.
 assert.deepEqual(limits(),['1000000','128000','8192']);
 assert(run('__f.nodes.status.innerHTML').includes('上下文 1000000 / 输出 128000'));
 run(`__type(__f,'max_output_tokens','64000');__type(__f,'name','beta-pro');`);
 assert.deepEqual(limits(),['32000','64000','4000'],'a typed limit is kept, the others follow the new match');
 run(`__type(__f,'name','alpha-chat-mini');`);
 assert.deepEqual(limits(),['128000','64000',''],'a match without limits restores the defaults it had filled');
 run(`globalThis.__f=__priceForm('new');__type(__f,'name','alpha-chat');`);
 assert.equal(run('__f.nodes.apply.hidden'),false);
 const status=run('__f.nodes.status.innerHTML');
 for(const text of ['Alpha-Chat','acme','公开模型名','fixture-source','2026-01-02'])assert(status.includes(text),`${text}: ${status}`);
 assert(!status.includes('不完全相同'),status);
 // A manual edit survives every later automatic match.
 run(`__type(__f,'output','12');__type(__f,'name','beta-pro');`);
 assert.deepEqual(shown(),['3','12','0.3','3'],'missing cache write falls back to the input price');
 const second=run('__f.nodes.status.innerHTML');
 assert(second.includes('缓存写入价，按输入价填入'),second);
 assert(second.includes('输出已手动修改'),second);
 assert(second.includes('当前标价与价格表不同'),second);
 // An unknown name clears what the catalog filled, and only that.
 run(`__type(__f,'name','<img src=x onerror=alert(1)>');`);
 assert.deepEqual(shown(),['0','12','0','0']);
 assert.equal(run('__f.nodes.apply.hidden'),true);
 const unknown=run('__f.nodes.status.innerHTML');
 assert(unknown.includes('没有')&&unknown.includes('&lt;img'),unknown);
 assert(!unknown.includes('<img'),'typed text must be escaped in the status line');
 // Applying the catalog on request restores every field, manual ones included.
 run(`__type(__f,'name','alpha-chat-mini-2026-03-04');ACT.priceApply({closest:()=>__f});`);
 assert.deepEqual(shown(),['0.15','0.6','0.15','0.15']);
 const tiered=run('__f.nodes.status.innerHTML');
 assert(!tiered.includes('<i>'),tiered);
 for(const text of ['不完全相同','超过上下文阈值后加价、思考输出单独计价、其他计价项','缓存读取、缓存写入价，按输入价填入'])assert(tiered.includes(text),`${text}: ${tiered}`);
 assert(!tiered.includes('已手动修改'),tiered);

 // Inline onboard overlay renders cleanly with channel fixture.
 run(`S.role='admin';openOnboardModal('channel-1');JSON.stringify(OV.onboard());`);
 // Editing a saved model never rewrites its prices on open or while typing.
 run(`globalThis.__f=__priceForm('edit',{name:'alpha-chat',input:'9',output:'9',cache_read:'9',cache_write:'9'});syncModelPrices(__f);`);
 assert.deepEqual(shown(),['9','9','9','9']);
 assert.deepEqual(limits(),['128000','4096',''],'limits of a saved model are never changed by a match');
 const editing=run('__f.nodes.status.innerHTML');
 assert(editing.includes('参考内置价格表')&&editing.includes('当前标价与价格表不同'),editing);
 assert.equal(run('__f.nodes.apply.hidden'),false);
 run(`ACT.priceApply({closest:()=>__f});`);
 assert.deepEqual(shown(),['2.5','10','1.25','3.125']);
 run(`globalThis.__f=__priceForm('edit',{name:'unlisted',input:'9',output:'9',cache_read:'9',cache_write:'9'});syncModelPrices(__f);ACT.priceApply({closest:()=>__f});`);
 assert.deepEqual(shown(),['9','9','9','9'],'no match means nothing to apply');

 // The filled values are what gets saved, in micros, with no free-model prompt.
 run(`__posted.length=0;globalThis.__f=__priceForm('new');__type(__f,'name','alpha-chat');`);
 await run(`S.role='admin';S.ov={type:'model',id:'new'};FORM.modelDo(__f)`);
 assert.deepEqual(JSON.parse(run('JSON.stringify(__posted[0].body.prices)')),{input:2500000,output:10000000,cache_read:1250000,cache_write:3125000});
 assert.equal(run('__posted[0].body.name'),'alpha-chat');
 assert.deepEqual(JSON.parse(run('JSON.stringify([__posted[0].body.config.context_window,__posted[0].body.config.max_output_tokens,__posted[0].body.config.default_output_tokens])')),[1000000,128000,8192]);
 // A default above the maximum is refused before anything is sent.
 run(`__posted.length=0;__type(__f,'default_output_tokens','128001');`);
 await assert.rejects(run(`S.ov={type:'model',id:'new'};FORM.modelDo(__f)`),/默认输出/);
 assert.equal(run('__posted.length'),0);

 // Without a catalog nothing is filled and the zero-price guard still applies.
 for(const missing of ['null','{}','{items:"oops"}']){
  run(`D.catalog=${missing};globalThis.__f=__priceForm('new');__type(__f,'name','alpha-chat');`);
  assert.deepEqual(shown(),['0','0','0','0'],missing);
  assert(run('__f.nodes.status.innerHTML').includes('未加载'),missing);
  assert.equal(run('__f.nodes.apply.hidden'),true,missing);
 }
 await assert.rejects(run(`S.ov={type:'model',id:'new'};FORM.modelDo(__f)`),/免费模型/);
 for(const html of [run(`D.catalog=null;S.role='admin';openOv('model','new');JSON.stringify(OV.model(S.ov))`)])assert(html.includes('内置价格表未加载'),html.slice(0,200));

 // Every bundled price must survive the dollars text the form shows and the
 // micros parser used on save; a lossy round trip would silently change prices.
 const bundled=JSON.parse(fs.readFileSync('src/api/model_prices.json','utf8'));
 run(`D.catalog=${JSON.stringify(bundled)};`);
 let checked=0;
 for(const item of bundled.items){
  assert.equal(run(`catalogMatch(${JSON.stringify(item.name)}).item.name`),item.name);
  assert.equal(run(`catalogMatch(${JSON.stringify(item.name.toUpperCase())}).item.name`),item.name);
  for(const value of Object.values(item.prices)){assert.equal(run(`micros(String(D.dollars(${value})))`),value,`${item.name} ${value}`);checked++;}
 }
 assert(bundled.items.length>=30&&checked>=bundled.items.length*2);
 assert(run(`JSON.stringify(OV.model({type:'model',id:'new'}))`).includes('data-price-status'));
 console.log(`PASS price catalog matching, auto-fill, manual precedence and ${checked} bundled prices round-trip`);
}).catch(error=>{console.error('FAIL price catalog form',error);process.exitCode=1;});

async function channelManagement(){
 const {run,elements}=frontendVM();
 const bar=elements.get('#batchbar'),header=element();
 elements.set('#tbl',element());
 elements.set('#tbl [data-act="chSelAll"]',header);
 run(`
   API.user={id:'admin',role:'admin',name:'Admin'};
   S.role='admin';S.page='channels';
   const until=new Date(Date.now()+3600000).toISOString();
   D.raw.channels=['a','b','c'].map(id=>({id,name:'渠道 '+id,protocol:'openai',base_url:'https://example.test',
     enabled:id!=='b',status:'ok',config:{auto_pause:false,category:id==='b'?'备用':'常用'},
     keys:[{id:'off',tail:'1111',enabled:false},{id:'cold',tail:'2222',enabled:true,cooldown_until:until}]}));
   D.settings.routing={auto_disable:false,sticky:false};
   const writes=[];
   API.identify=async()=>API.user;
   loadData=async()=>{D.rebuild();return true;};
   API.patch=async(path,body)=>{
     writes.push(['PATCH',path,body]);
     const row=D.raw.channels.find(c=>c.id===path.split('/')[3]);
     if(path.includes('/keys/'))row.keys.find(k=>k.id===path.split('/').at(-1)).enabled=body.enabled;
     else row.enabled=body.enabled;
   };
   API.delete=async path=>{writes.push(['DELETE',path]);D.raw.channels=D.raw.channels.filter(c=>path!==pathId('channels',c.id));};
   API.post=async(path,body)=>{writes.push(['POST',path,body]);return {};};
   toast=()=>{};
   D.rebuild();render();
 `);
 const batch=value=>run(`ACT.chBatch({dataset:{v:'${value}'}})`);
 const writes=()=>JSON.parse(run('JSON.stringify(writes)'));
 const search=query=>run(`window.relayInput({dataset:{q:'chQuery'},value:${JSON.stringify(query)}})`);
 run("ACT.chSel({dataset:{id:'a'},checked:true})");
 assert.match(bar.innerHTML,/已选 1 个渠道/);
 assert.equal(header.indeterminate,true);
 run("ACT.chSel({dataset:{id:'a'},checked:false})");
 assert.equal(bar.innerHTML,'');
 run("pgState('channels').size=1;ACT.chSelAll({checked:true})");
 assert.match(bar.innerHTML,/已选 3 个渠道/);
 assert.equal(header.checked,true);
 await run("window.relayChange({dataset:{sel:'chCat'},value:'常用'})");
 assert.match(bar.innerHTML,/已选 2 个渠道/);
 search('渠道 a');
 assert.match(bar.innerHTML,/已选 1 个渠道/);
 // Even if the stored selection is stale, no hidden channel reaches the API.
 run("S.chSel.push('b','missing')");
 await batch('off');
 assert.deepEqual(writes(),[['PATCH','/api/channels/a',{enabled:false}]]);
 run("ACT.chSelAll({checked:true})");
 search('无匹配');
 assert.equal(bar.innerHTML,'');
 run("S.chSel=['a']");
 for(const action of ['del','on','off','test'])await batch(action);
 assert.equal(run('S.ov'),null);
 assert.equal(writes().length,1);

 run("S.chCat='all';S.chQuery='';S.chSel=['b','c'];writes.length=0;");
 await batch('del');
 assert.match(run('S.ov.text'),/2 个渠道/);
 run("S.chQuery='渠道 b'");
 await assert.rejects(run('ACT.confirmDo()'),/选择已变化/);
 assert.deepEqual(writes(),[]);
 assert.match(run('channelsTable()'),/data-act="chDel" data-id="b"/);
 run("openOv('channel','new')");
 assert.equal(run('S.ov.tab'),'basic');
 assert.match(run('OV.channel().subhead'),/基本配置/);
 assert.match(run('OV.channel().subhead'),/高级设置/);
 assert.doesNotMatch(run('OV.channel().body'),/data-act="chDel"|autoPause/);
 assert.equal(run("'auto_pause' in channelPayload(S.draft).config"),false);
 run("S.draft.name='草稿渠道';ACT.openChAdvanced();");
 assert.equal(run('S.ov.tab'),'advanced');
 assert.match(run('OV.channel().body'),/最大会话数/);
 assert.match(run('OV.channel().body'),/出站代理/);
 run("S.draft.maxSessions='5';S.draft.sched.on='true';");
 assert.equal(run('chAdvancedCount(S.draft)'),2);
 assert.match(run('OV.channel().body'),/结束时间/);
 run("ACT.chTab({dataset:{tab:'basic'}});");
 assert.equal(run('S.ov.tab'),'basic');
 assert.equal(run('S.draft.name'),'草稿渠道');
 assert.equal(run('S.draft.maxSessions'),'5');

 run("openOv('channel','b');S.draft.name='未保存的名称';");
 const body=run('OV.channel().body');
 assert.match(body,/data-act="chDel" data-id="b"/);
 assert.match(body,/已停用/);
 assert.match(body,/临时冷却/);
 assert.match(body,/冷却至/);
 assert.doesNotMatch(body,/已失效|autoPause/);
 assert.doesNotMatch(run('settingsPage().body'),/凭据失败自动停用|routing\.auto_disable/);
 assert.equal(run("'auto_pause' in channelPayload(S.draft).config"),false);
 await run("saveSetting('routing',{cooldown_seconds:120})");
 assert.deepEqual(writes()[0],['POST','/api/settings/routing',{auto_disable:false,sticky:false,cooldown_seconds:120}]);

 run("writes.length=0;S.draft.newKey='fixture-pending';ACT.addKey();");
 assert.match(run('OV.channel().body'),/待保存/);
 await run("ACT.setChKeyEnabled({dataset:{id:'b',keyId:'off',enabled:'true'}})");
 assert.deepEqual(writes(),[['PATCH','/api/channels/b/keys/off',{enabled:true}]]);
 assert.equal(run("S.draft.keys.find(k=>k.id==='off').enabled"),true);
 assert.equal(run("upstreamKeyUsable(S.draft.keys.find(k=>k.id==='cold'))"),false);
 assert.equal(run("upstreamKeyUsable({enabled:true,cooldownUntil:new Date(0).toISOString()})"),true);
 assert.equal(run('S.draft.keys.length'),3);
 assert.equal(run('S.draft.name'),'未保存的名称');

 run("writes.length=0;ACT.chDel({dataset:{id:'b'}})");
 const warning=run('S.ov.text');
 for(const text of ['渠道 b','上游密钥','路由','历史调用','账务'])assert(warning.includes(text));
 run("ACT.closeOv()");
 assert.equal(run('S.ov.type'),'channel');
 assert.equal(run('S.draft.name'),'未保存的名称');
 assert.deepEqual(writes(),[]);
 run("ACT.chDel({dataset:{id:'b'}})");
 await run('ACT.confirmDo()');
 assert.deepEqual(writes(),[['DELETE','/api/channels/b']]);
 assert.equal(run('S.ov'),null);
 console.log('PASS channel selection, scoped deletion, key recovery and legacy settings');
}
async function productAndDropdowns(){
 const {sandbox,run}=frontendVM();
 const logsCalls=[];
 sandbox.__logsMock=url=>{
  logsCalls.push(url);
  return {items:[{id:'log-new',user_id:'u1',user_name:'Admin',key_name:'主密钥',model:'gpt-4o',status:'succeeded',stream:true,input_tokens:10,output_tokens:20,cache_read_tokens:0,cache_write_tokens:0,cost_micros:100,ttfb_ms:120,total_ms:450,created_at:new Date().toISOString(),attempts:[{channel_id:'c1'}]}],total:1};
 };
 run(`
  Object.assign(API,{
   user:{id:'u1',role:'admin',name:'Admin',email:'a@test.local'},
   async get(url){return url.startsWith('/api/logs')?__logsMock(url):{items:[]};},
   async post(){return {};},
   async patch(){return {};},
   async delete(){return {};},
  });
  D.raw.groups=[{id:'g1',name:'default',rate_ppm:1000000,note:'',models:['gpt-4o','gemini-2.5-pro']}];
  D.raw.channels=[
   {id:'c1',name:'OpenAI 渠道',protocol:'openai',base_url:'https://a.example',enabled:true,concurrency:3,load_factor:1,keys:[{id:'k1',tail:'1111',enabled:true}],config:{category:'中转',available_models:['gpt-4o','gpt-4o-mini']}},
   {id:'c2',name:'Gemini 渠道',protocol:'gemini',base_url:'https://b.example',enabled:true,concurrency:3,load_factor:1,keys:[{id:'k2',tail:'2222',enabled:true}],config:{category:'官方',available_models:['gemini-2.5-pro','gemini-2.5-flash']}},
  ];
  D.raw.models=[
   {name:'gpt-4o',group_id:'g1',enabled:true,prices:{input:2500000,output:10000000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:'c1',upstream_model:'gpt-4o',weight:100}]],config:{vendor:'openai',listed:true}},
   {name:'gemini-2.5-pro',group_id:'g1',enabled:true,prices:{input:1250000,output:10000000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:'c2',upstream_model:'gemini-2.5-pro',weight:100}]],config:{vendor:'google',listed:true}},
  ];
  D.raw.keys=[
   {id:'uk1',user_id:'u1',name:'生产密钥',prefix:'sk-prod',tail:'9999',enabled:true,model_patterns:['gpt-4o'],allowed_ips:[],rpm:60,concurrency:5,used_micros:0,quota_micros:null},
   {id:'uk2',user_id:'u1',name:'全模型密钥',prefix:'sk-all0',tail:'8888',enabled:true,model_patterns:['*'],allowed_ips:[],rpm:60,concurrency:5,used_micros:0,quota_micros:null},
  ];
  ME='u1';S.role='admin';S.page='channels';D.rebuild();
 `);
 // 1. Dead top-bar refreshBal button removed
 assert.doesNotMatch(run('pChannels().act'),/refreshBal/);

 // 2. Channel discovered models support status filter and removal
 run("openOv('channel','c1');");
 assert.match(run('OV.channel().body'),/data-ch-mfilter="1"/);
 assert.match(run('OV.channel().body'),/data-act="rmAvailModel"/);
 run("S.chModelFilter='unbound';");
 assert.match(run('OV.channel().body'),/gpt-4o-mini/);
 assert.doesNotMatch(run('OV.channel().body'),/data-v="gpt-4o"/);
 run("S.chModelFilter='all';ACT.rmAvailModel({dataset:{v:'gpt-4o-mini'}});");
 assert.equal(run('JSON.stringify(S.draft.avail)'),JSON.stringify(['gpt-4o']));
 run('closeOv()');

 // 3. Route editor uses unified data-list combobox (no native list=) and auto-updates upstream on channel switch
 run("S.page='models';S.model='gpt-4o';S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;");
 const modelsHtml=run('pModels().body');
 assert.match(modelsHtml,/data-rt="0\.0\.upstream_model"[^>]*data-list="rt-up-0-0"/);
 assert.doesNotMatch(modelsHtml,/data-rt="0\.0\.upstream_model"[^>]*\slist=/);
 await run("relayChange({dataset:{rt:'0.0.channel_id'},value:'c2'})");
 assert.equal(run('S.routeEdit[0][0].channel_id'),'c2');
 assert.equal(run('S.routeEdit[0][0].upstream_model'),'gemini-2.5-pro');
 assert.equal(run('S.routeDirty'),true);

 // 4. Switching model while route is dirty prompts confirmation instead of silent loss
 run("ACT.pickModel({dataset:{id:'gemini-2.5-pro'}});");
 assert.equal(run('S.model'),'gpt-4o');
 assert.equal(run('S.ov.type'),'confirm');
 assert.match(run('S.ov.title'),/未保存/);
 await run('ACT.confirmDo()');
 assert.equal(run('S.model'),'gemini-2.5-pro');
 assert.equal(run('S.routeDirty'),false);

 // 5. Onboard modal uses data-list, supports filtering, and live-updates #ob-foot-hint
 await run("openOnboardModal('c1');");
 const obHtml=run('OV.onboard().body');
 assert.match(obHtml,/data-list="public-model-options"/);
 assert.doesNotMatch(obHtml,/\slist="public-model-options"/);
 assert.match(run('OV.onboard().foot'),/id="ob-foot-hint"/);
 run("S.onboard.filter='unbound';");
 assert.equal(run('onboardFilteredRows(S.onboard).length'),1);
 assert.equal(run('onboardFilteredRows(S.onboard)[0].upstream'),'gpt-4o-mini');
 run("S.onboard.rows.find(r=>r.upstream==='gpt-4o-mini').input='1';S.onboard.rows.push(buildOnboardRow('c1','custom-unpriced',true));S.onboard.filter='missing';");
 assert.equal(run('onboardFilteredRows(S.onboard).length'),1);
 assert.equal(run('onboardFilteredRows(S.onboard)[0].upstream'),'custom-unpriced');
 run('closeOv()');

 // 6. Setup page links selected key placeholder & available models
 run("S.role='user';S.page='setup';S.cfgKey='uk1';");
 const setup1=run('pSetup().body');
 assert.match(setup1,/sk-prod…9999/);
 assert.match(setup1,/该密钥可用的模型（1）/);
 run("S.cfgKey='uk2';");
 const setup2=run('pSetup().body');
 assert.match(setup2,/sk-all0…8888/);
 assert.match(setup2,/你能用的模型/);

 // 7. Logs manual refresh and auto-refresh toggle
 run("S.role='admin';S.page='logs';S.logAutoRefresh=false;");
 const logsAct=run('pLogs().act');
 assert.match(logsAct,/class="switch" data-act="toggleLogAuto"/);
 assert.match(logsAct,/data-act="refreshLogs"/);
 await run('ACT.refreshLogs()');
 assert(logsCalls.length>=1,'expected logs refresh API call');
 assert.equal(run('LOGS.some(l=>l.id==="log-new")'),true);
 await run('ACT.toggleLogAuto()');
 assert.equal(run('S.logAutoRefresh'),true);
 assert(run('Boolean(UI.logTimer)'),'expected auto-refresh timer active');
 await run('ACT.toggleLogAuto()');
 assert.equal(run('S.logAutoRefresh'),false);
 assert.equal(run('UI.logTimer'),null);
 // Pending geolocation completes even when continuous auto-refresh is disabled.
 run('LOGS[0].geoPending=true;syncLogAutoRefresh()');
 assert(run('Boolean(UI.logTimer)'));
 run('LOGS[0].geoPending=false;syncLogAutoRefresh()');
 assert.equal(run('UI.logTimer'),null);

 // 8. API key creation model picker dropdown (empty => ['*'], picked => selected models) & key list copy button
 const keyPosts=[], copied=[];
 sandbox.__keyPost=(url,body)=>{
  keyPosts.push([url,body]);
  if(url.endsWith('/secret'))return {token:'sk-relay-copied-secret'};
  return {item:{id:'new-k',name:body.name},token:'sk-relay-created-secret'};
 };
 sandbox.__copied=text=>copied.push(text);
 run(`
  Object.assign(API,{async post(url,body){return __keyPost(url,body);}});
  copyText=text=>__copied(text);
  redrawData=async()=>{};
  S.role='admin';S.page='keys';
 `);
 const newKeyHtml=run('OV.newKey().body');
 assert.match(newKeyHtml,/data-msel="keyModels"/);
 assert.match(newKeyHtml,/全部模型（不限制）/);
 assert.match(newKeyHtml,/name="model_pick" value="gpt-4o"/);
 assert.match(newKeyHtml,/name="model_pick" value="gemini-2\.5-pro"/);
 const keysTblHtml=run('keysTable()');
 assert.match(keysTblHtml,/data-act="copyKey" data-id="uk1"/);
 assert.match(keysTblHtml,/data-act="openOv" data-t="editKey" data-id="uk1"/);
 await run("ACT.copyKey({dataset:{id:'uk1'}})");
 assert.deepEqual(keyPosts[keyPosts.length-1],['/api/keys/uk1/secret',undefined]);
 assert.deepEqual(copied,['sk-relay-copied-secret']);
 // Edit Key modal pre-checks existing model restrictions & submits PATCH
 const editKeyHtml=run("OV.editKey({id:'uk1'}).body");
 assert.match(editKeyHtml,/data-form="keyEditDo"/);
 assert.match(editKeyHtml,/value="gpt-4o" checked/);
 assert.match(editKeyHtml,/已选 1 个模型/);
 const editAllHtml=run("OV.editKey({id:'uk2'}).body");
 assert.match(editAllHtml,/全部模型（不限制）/);
 // Key form submission: none checked => ['*'], checked => exact model list
 await run(`
  function mkKeyForm(name,picked){return {
   elements:{namedItem:n=>({name:{value:name},user_id:{value:'u1'},limit:{value:''},rpm:{value:'60'},conc:{value:'0'},exp:{value:'0'},ip:{value:''}}[n]||null)},
   querySelectorAll:sel=>sel==='input[name="model_pick"]:checked'?picked.map(v=>({value:v})):[],
  };}
  FORM.keyDo(mkKeyForm('测试密钥',[]));
 `);
 assert.equal(JSON.stringify(keyPosts[keyPosts.length-1][1].model_patterns),JSON.stringify(['*']));
 await run(`FORM.keyDo(mkKeyForm('限模型密钥',['gpt-4o']));`);
 assert.equal(JSON.stringify(keyPosts[keyPosts.length-1][1].model_patterns),JSON.stringify(['gpt-4o']));
 // Clipboard failure fallback opens keyDone modal so user can still manually copy
 await run(`(async()=>{copyText=(text,onFail)=>{if(onFail)onFail();};S.ov=null;await ACT.copyKey({dataset:{id:'uk1'}});})()`);
 assert.equal(run('S.ov.type'),'keyDone');
 assert.equal(run('S.ov.key'),'sk-relay-copied-secret');
 run('closeOv()');

 // 9. Channel probe settings (frequency + alert_down hydration) & configurable default model capabilities
 const patchCalls=[];
 sandbox.__patchMock=(url,body)=>{patchCalls.push([url,body]);return {item:{}};};
 run(`
  Object.assign(API,{async patch(url,body){return __patchMock(url,body);}});
  S.ov={type:'editKey',id:'uk1'};
 `);
 await run(`FORM.keyEditDo(mkKeyForm('生产密钥-更新',['gpt-4o','gemini-2.5-pro']))`);
 assert.equal(patchCalls[patchCalls.length-1][0],'/api/keys/uk1');
 assert.equal(JSON.stringify(patchCalls[patchCalls.length-1][1].model_patterns),JSON.stringify(['gpt-4o','gemini-2.5-pro']));
 run(`S.ov={type:'editKey',id:'uk1'};`);
 await run(`FORM.keyEditDo(mkKeyForm('生产密钥-全模型',[]))`);
 assert.equal(JSON.stringify(patchCalls[patchCalls.length-1][1].model_patterns),JSON.stringify(['*']));
 run(`
  D.raw.jobs=[{name:'channel_health',config:{kind:'channel_health'},enabled:true,every_seconds:300,last_run:null,next_run_at:new Date().toISOString()}];
  D.settings.site={alert_down:false,alert_balance:true,default_model_capabilities:['stream','tools','vision','reasoning']};
  D.rebuild();hydrateSettings();
 `);
 assert.equal(run('S.sw.alertDown'),false);
 assert.match(run('pChannels().act'),/data-t="probeSettings"/);
 assert.match(run('pChannels().act'),/不发通知/);
 assert.match(run('pTasks().body'),/不发通知/);
 assert.match(run('OV.probeSettings({id:"channel_health"}).body'),/name="every_seconds"[^>]*value="300"/);
 assert.doesNotMatch(run('OV.probeSettings({id:"channel_health"}).body'),/name="alert_down" checked/);
 assert.equal(run('JSON.stringify(D.defaultModelCapabilities())'),JSON.stringify(['stream','tools','vision','reasoning']));
 const newModelHtml=run('OV.model({id:"new"}).body');
 assert.match(newModelHtml,/value="vision" checked/);
 assert.match(newModelHtml,/value="reasoning" checked/);
 assert.match(newModelHtml,/data-act="saveDefaultModelCaps"/);
 assert.equal(run("JSON.stringify(buildOnboardRow('c1','brand-new-model',true).capabilities)"),JSON.stringify(['stream','tools','vision','reasoning']));
 await run(`
  FORM.probeSettingsDo({
   elements:{namedItem:n=>({job_id:{value:'channel_health'},every_seconds:{value:'120'},enabled:{checked:true},alert_down:{checked:true}}[n]||null)}
  })
 `);
 assert.equal(JSON.stringify(patchCalls[patchCalls.length-1]),JSON.stringify(['/api/jobs/channel_health',{enabled:true,every_seconds:120}]));
 assert.equal(run('S.sw.alertDown'),true);

 // 10. Model & channel upstream_client presets, custom API keys (unlimited length + XSS escaping), and 24h model health bar chart
 const newKeyCustomHtml=run('OV.newKey().body');
 assert.match(newKeyCustomHtml,/name="custom_key"/);
 assert.doesNotMatch(newKeyCustomHtml,/name="custom_key"[^>]*maxlength/);
 const editKeyCustomHtml=run("OV.editKey({id:'uk1'}).body");
 assert.match(editKeyCustomHtml,/name="custom_key"/);
 assert.doesNotMatch(editKeyCustomHtml,/name="custom_key"[^>]*maxlength/);
 await run(`
  function mkCustomKeyForm(name,customKey){return {
   elements:{namedItem:n=>({name:{value:name},custom_key:{value:customKey},user_id:{value:'u1'},limit:{value:''},rpm:{value:'60'},conc:{value:'0'},exp:{value:'0'},ip:{value:''}}[n]||null)},
   querySelectorAll:()=>[],
  };}
  FORM.keyDo(mkCustomKeyForm('超长自定义密钥','k'.repeat(500)));
 `);
 assert.equal(keyPosts[keyPosts.length-1][1].custom_key,'k'.repeat(500));
 run(`S.ov={type:'editKey',id:'uk1'};`);
 await run(`FORM.keyEditDo(mkCustomKeyForm('生产密钥','my-updated-custom-key'))`);
 assert.equal(patchCalls[patchCalls.length-1][1].custom_key,'my-updated-custom-key');
 // keyMask escapes HTML characters and handles empty prefix/tail cleanly
 assert.equal(run("keyMask({prefix:'',tail:''})"),'••••••••');
 assert.equal(run("h(keyMask({prefix:'<b>x',tail:'y>'}))"),'&lt;b&gt;x••••••••y&gt;');
 // Channel & model upstream_client UI and payloads
 run("openOv('channel','c1');ACT.openChAdvanced();");
 assert.match(run('OV.channel().body'),/data-client-picker="channel"/);
 assert.match(run('OV.channel().body'),/claude-code/);
 run("S.draft.upstreamClient='codex';");
 assert.equal(run('channelPayload(S.draft).config.upstream_client'),'codex');
 run('closeOv()');
 const modelClientHtml=run('OV.model({id:"gpt-4o"}).body');
 assert.match(modelClientHtml,/name="upstream_client"/);
 assert.match(modelClientHtml,/gemini-cli/);
 assert.match(run("clientPicker('model','codex@9.8.7')"),/value="9.8.7"/);
 assert.match(run("clientPicker('channel','custom:My App/3 <b>')"),/My App\/3 &lt;b&gt;/);
 assert.doesNotMatch(run("clientPicker('channel','custom:My App/3 <b>')"),/<b>/);
 assert.equal(run("clientUserAgent('claude-code@9.8.7')"),'claude-cli/9.8.7 (external, cli)');
 assert.equal(run("clientUserAgent('custom:My App/3.4 (Linux)')"),'My App/3.4 (Linux)');
 // 24-hour model health bar chart on both admin and user model pages
 run(`
  const hourNow=Math.floor(Date.now()/3600000)*3600000;
  D.stats={model_health_hourly:[{model:'gpt-4o',hour:new Date(hourNow).toISOString(),requests:5,succeeded:4,failed:1,ttfb_ms:180}]};
  D.periods={all:D.stats,trend:D.stats,channels:D.stats,keys:D.stats,month:D.stats};
  applyServerStatistics(drMidnight(-1));
 `);
 const adminMhHtml=run("S.role='admin';S.page='models';S.model='gpt-4o';S.mhView='chart';pModels().body");
 assert.match(adminMhHtml,/data-model-health="gpt-4o"/);
 assert.match(adminMhHtml,/近 24 小时请求健康状态/);
 assert.match(adminMhHtml,/80\.0%/);
 const userMhHtml=run("S.role='user';S.page='models';S.umodel='gpt-4o';S.mhView='chart';publicModelsPage().body");
 assert.match(userMhHtml,/data-model-health="gpt-4o"/);
 assert.match(userMhHtml,/近 24 小时请求健康状态/);
 const svgHtml=run("svgModelHealth(640,modelHealthBuckets('gpt-4o'),'gpt-4o')");
 assert.equal((svgHtml.match(/class="hit"/g)||[]).length,24);
 assert.match(svgHtml,/成功/);
 assert.match(svgHtml,/失败/);
 assert.match(svgHtml,/80\.0%/);

 // A log-only refresh must not erase the site-wide model health snapshot.
 run("S.page='logs';S.role='admin';S.logAutoRefresh=false;");
 await run('refreshLogsOnly({silent:true})');
 assert.equal(run("sum(modelHealthBuckets('gpt-4o'),b=>b.req)"),5);
 assert.match(run("S.page='models';pModels().body"),/80\.0%/);

 // Navigating to logs while role is already loaded refreshes logs automatically, and API.all batches multi-page reads.
 run(`
  __logNavCalls=[];
  UI.loadedRole='admin';S.role='admin';S.page='overview';
  const __origGet=API.get;
  API.get=async p=>{
   __logNavCalls.push(p);
   if(p.startsWith('/api/logs?')){
    const u=new URL('http://local'+p);const pg=Number(u.searchParams.get('page')||1);
    if(pg===1)return {items:[{id:'log-nav-1',user_id:'u1',model:'gpt-4o',protocol:'chat',status:'succeeded',created_at:new Date().toISOString(),finished_at:new Date().toISOString(),usage:{tokens:{input_tokens:1,output_tokens:2}},billed_micros:1,cost_micros:1,elapsed_ms:100,ttfb_ms:20,metadata:{stream:true},attempts:[]}],total:201};
    if(pg===2)return {items:[{id:'log-nav-2',user_id:'u1',model:'gpt-4o',protocol:'chat',status:'succeeded',created_at:new Date().toISOString(),finished_at:new Date().toISOString(),usage:{tokens:{input_tokens:1,output_tokens:2}},billed_micros:1,cost_micros:1,elapsed_ms:100,ttfb_ms:20,metadata:{stream:true},attempts:[]}],total:201};
    return {items:[{id:'log-nav-3',user_id:'u1',model:'gpt-4o',protocol:'chat',status:'succeeded',created_at:new Date().toISOString(),finished_at:new Date().toISOString(),usage:{tokens:{input_tokens:1,output_tokens:2}},billed_micros:1,cost_micros:1,elapsed_ms:100,ttfb_ms:20,metadata:{stream:true},attempts:[]}],total:201};
   }
   return __origGet.call(API,p);
  };
  location.hash='#/admin/logs';
 `);
 await run('window.relayNavigate()');
 await new Promise(r=>setTimeout(r,20));
 assert.equal(run('__logNavCalls.filter(p=>p.startsWith("/api/logs?")).length'),3,'navigating to logs must auto-refresh and fetch all pages');
 assert.deepEqual(JSON.parse(run('JSON.stringify(LOGS.map(l=>l.id))')),['log-nav-1','log-nav-2','log-nav-3']);

 // 11. Call logs display actual arbitrary client name + full UA tooltip + IP city/region
 run(`
  D.raw.logs=[{id:'log-client-geo',user_id:'u1',api_key_id:'uk1',model:'gpt-4o',protocol:'chat',status:'succeeded',created_at:new Date().toISOString(),finished_at:new Date().toISOString(),usage:{tokens:{input_tokens:5,output_tokens:5}},billed_micros:10,cost_micros:5,elapsed_ms:200,ttfb_ms:50,metadata:{stream:true,client:'CherryStudio/1.4.2',user_agent:'CherryStudio/1.4.2 (macOS)',ip:'8.8.4.4',region:'中国 广东省 深圳市'},attempts:[{id:'a1',channel_id:'c1',status_code:200,elapsed_ms:200,cost_micros:5}]}];
  D.rebuild();S.role='admin';S.page='logs';S.logQuery='';S.logFilter='all';S.logModel='all';S.logStream='all';S.logCh='all';
 `);
 const logTblHtml=run('logsTable()');
 assert.match(logTblHtml,/CherryStudio\/1\.4\.2/);
 assert.match(logTblHtml,/title="CherryStudio\/1\.4\.2 \(macOS\)"/);
 assert.match(logTblHtml,/8\.8\.4\.4/);
 assert.match(logTblHtml,/中国 广东省 深圳市/);
 const logDetailHtml=run("OV.log({id:'log-client-geo'}).body");
 assert.match(logDetailHtml,/CherryStudio\/1\.4\.2 \(macOS\)/);
 assert.match(logDetailHtml,/中国 广东省 深圳市/);
 run(`D.raw.logs[0].metadata={client:'unknown',user_agent:'My Custom App/2.0 <script>alert(1)</script>',ip:'2001:db8::1'};D.rebuild()`);
 const arbitraryClientHtml=run('logsTable()');
 assert.match(arbitraryClientHtml,/My Custom App\/2\.0 &lt;script&gt;/);
 assert.doesNotMatch(arbitraryClientHtml,/<script>/);
 assert.match(arbitraryClientHtml,/归属地暂不可用/);
 run(`D.raw.logs[0].metadata={};D.rebuild()`);
 assert.match(run('logsTable()'),/未记录/);

 console.log('PASS product UX, unified model dropdowns, onboard filters, logs auto-refresh, key model picker, key copy, probe settings, default model capabilities, upstream_client, custom keys, 24h model health, actual log client and IP geo');
}
channelManagement()
 .then(()=>productAndDropdowns())
 .then(()=>modelHealthRefresh())
 .then(()=>imageGenerationFrontend())
 .then(()=>modelsRoutingAndChannelsUx())
 .then(()=>adminDiagnosticsAndUserIsolation())
 .then(()=>channelModelSyncAndOffboard())
 .then(()=>logConversationViewer())
 .then(()=>bilingualI18nAndCodeBasedLogic())
 .catch(error=>{console.error('FAIL frontend regression',error);process.exitCode=1;});

async function modelHealthRefresh(){
 const {sandbox,run}=frontendVM();
 const requests=[];
 const stats=count=>({summary:{requests:count},model_health_hourly:[{model:'health-model',hour:new Date(Math.floor(Date.now()/3600000)*3600000).toISOString(),requests:count,succeeded:count-1,failed:1}]});
 let response=stats(6);
 sandbox.__get=path=>{requests.push(path);return response;};
 run(`API.user={id:'health-admin',role:'admin'};UI.loadedRole='admin';S.role='admin';
  D.stats={summary:{requests:99}};location.hash='#/admin/models';
  API.get=async path=>__get(path);render=()=>{};syncLogAutoRefresh=()=>{};`);
 const total=()=>run("sum(modelHealthBuckets('health-model'),b=>b.req)");
 await run('window.relayNavigate()');
 assert.equal(total(),6,'entering the model page loads current site-wide request totals');
 assert.equal(requests[0],'/api/stats?days=1');
 assert.equal(run('D.stats.summary.requests'),99,'health refresh must not replace the selected usage range');
 assert.equal(run("sum(modelHealthBuckets('health-model'),b=>b.fail)"),1);
 run('aggregateActualData()');
 assert.equal(total(),6,'an empty personal log list must not erase site-wide health');

 // Returning to the same role reloads new requests without a full page reload.
 run("location.hash='#/admin/logs'");await run('window.relayNavigate()');
 response=stats(8);
 run("location.hash='#/admin/models'");await run('window.relayNavigate()');
 assert.equal(total(),8);

 // Request failures keep the last known totals and show a recoverable error.
 response=run("Promise.reject(new Error('health unavailable'))");
 await run('window.relayNavigate()');
 assert.equal(total(),8);
 assert.match(run('UI.errors.join()'),/模型健康状态: health unavailable/);
 response={};await run('window.relayNavigate()');
 assert.equal(total(),8,'a malformed response is not an empty health result');
 assert.equal(run('UI.errors.length'),1);
 response=stats(9);await run('window.relayNavigate()');
 assert.equal(total(),9);assert.equal(run('UI.errors.length'),0);

 // A slow response must not overwrite newer navigation/account data.
 let resolveOld;
 response=new Promise(resolve=>{resolveOld=resolve;});
 const oldNavigation=run('window.relayNavigate()');
 response=stats(10);await run('window.relayNavigate()');
 resolveOld(stats(1));await oldNavigation;
 assert.equal(total(),10);
 response=new Promise(resolve=>{resolveOld=resolve;});
 const oldAccount=run('refreshModelHealth()');
 run("API.user={id:'health-reader',role:'user'};S.role='user';UI.loadedRole='user';location.hash='#/user/models';++UI.generation;");
 response=stats(11);await run('window.relayNavigate()');
 assert.equal(requests.at(-1),'/api/stats?days=1&mode=mine');
 resolveOld(stats(100));await oldAccount;
 assert.equal(total(),11);
 response={model_health_hourly:[]};await run('window.relayNavigate()');
 assert.equal(total(),0,'a successful empty response clears expired request totals');
 console.log('PASS model health navigation freshness, log independence, failure recovery and stale response isolation');
}


async function imageGenerationFrontend(){
 const {sandbox,run}=frontendVM();
 run(`API.user={id:'image-user',role:'user'};S.role='user';ME='image-user';render=()=>{};
   GROUPS.splice(0,GROUPS.length,{id:'ig',name:'image-group',rate:1.5});
   const imageRaw={name:'image-public',enabled:true,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],group_id:'ig',group_name:'image-group',rate_ppm:1500000,config:{image_generation:{provider:'openai',max_images:2,variants:[{size:'64x64',quality:'medium',aspect_ratio:'',price_micros:101}]}}};
   MODELS.splice(0,MODELS.length,D.model(imageRaw));S.playMode='image';S.playModel='image-public';S.playImageCount='2';S.playImageVariant='0';S.playPrompt='a leaf';S.playStream='on';`);
 const body=run('playPayload()');assert.equal(body.protocol,'images');assert.equal(body.stream,false);assert.equal(body.n,2);assert.equal(body.size,'64x64');assert.equal(body.max_tokens,undefined);
 assert.equal(run('imageRetailMicros(MODELS[0].raw.config.image_generation.variants[0],MODELS[0])'),152);
 assert.match(run('pPlay().body'),/\$0\.000152/);assert.doesNotMatch(run('pPlay().body'),/data-sel="playStream"/);
 assert.match(run('publicModelsPage().body'),/图片价格（美元 \/ 张）/);
 // Text client examples must not select image-only models from the shared catalog.
 run("S.cfgTab='sdk';KEYS.splice(0,KEYS.length);");
 assert.doesNotMatch(run('pSetup().body').match(/<pre>([\s\S]*?)<\/pre>/)[1],/image-public/);
 run("MODELS.push(D.model({...imageRaw,name:'text-public',capabilities:[],config:{}}));");
 assert.match(run('pSetup().body').match(/<pre>([\s\S]*?)<\/pre>/)[1],/text-public/);

 run(`MODELS[0].raw.config.image_generation={provider:'gemini',max_images:1,variants:[{size:'1K',quality:'',aspect_ratio:'16:9',price_micros:100000}]}`);
 const gemini=run('playPayload()');assert.equal(gemini.protocol,'gemini');assert.equal(gemini.generationConfig.imageConfig.aspectRatio,'16:9');assert.equal(gemini.generationConfig.maxOutputTokens,undefined);
 // Edits use their own price and preserve only the explicitly selected input.
 run(`S.playImageOperation='edit';MODELS[0].raw.config.image_generation.editing={max_input_images:2,masks:false};MODELS[0].raw.config.image_generation.variants[0].edit_price_micros=200000;S.playInputFiles=[{data:'data:image/png;base64,YWJj',mimeType:'image/png',size:3,name:'reference.png'}];`);
 const editGemini=run('playPayload()');assert.equal(editGemini.generationConfig.maxOutputTokens,undefined);assert.equal(editGemini.contents[0].parts[1].inlineData.data,'YWJj');
 assert.equal(run('imageRetailMicros(MODELS[0].raw.config.image_generation.variants[0],MODELS[0],true)'),300000);
 run(`S.playImageCount='1';MODELS[0].raw.config.image_generation.provider='openai';S.playMask={data:'data:image/png;base64,bWFzaw=='};`);
 const editOpenAI=run('playPayload()');assert.equal(editOpenAI.protocol,'image_edits');assert.equal(editOpenAI.images[0].image_url,'data:image/png;base64,YWJj');assert.equal(editOpenAI.mask.image_url,'data:image/png;base64,bWFzaw==');
 run(`S.playInputFiles=[];S.playMask=null;`);assert.throws(()=>run('playPayload()'),/上传参考图/);
 // A file read started by an earlier account cannot restore its upload.
 let resolveUpload;sandbox.__uploadPromise=new Promise(resolve=>{resolveUpload=resolve;});sandbox.__file=new Blob(['abc'],{type:'image/png'});
 run(`imageDataUrl=()=>__uploadPromise;`);const pendingUpload=run('uploadPlayImages([__file])');
 run(`clearPlayImageInputs();API.user={id:'next-account',role:'user'};`);resolveUpload('data:image/png;base64,YWJj');await pendingUpload;assert.equal(run('S.playInputFiles.length'),0);assert.equal(run('S.playUploading'),false);
 run(`S.playImageOperation='generate';`);
 // Responses uses a separate image tool and preserves a scoped response handle.
 run(`MODELS[0].raw.config.image_generation.max_images=1;MODELS[0].raw.config.image_generation.responses={tool_model:'priced-image-tool'};MODELS[0].raw.config.image_generation.conversation={max_turns:3};S.playCh='auto';S.playPrompt='leaf';`);
 const responseImage=run('playPayload()');assert.equal(responseImage.protocol,'responses');assert.equal(responseImage.tools[0].model,'priced-image-tool');assert.equal(responseImage.tools[0].action,'generate');assert.equal(responseImage.max_tool_calls,1);assert.equal(responseImage.parallel_tool_calls,false);
 run(`acceptImageConversation({id:'resp_scoped'},playPayload());ACT.playContinueImage();S.playPrompt='make blue';`);
 const continued=run('playPayload()');assert.equal(continued.previous_response_id,'resp_scoped');assert.equal(continued.tools[0].action,'edit');assert.equal(continued.input[0].content.length,1);
 run(`S.playImageConversation.turn=3;`);assert.throws(()=>run('playPayload()'),/轮数上限/);
 run(`resetPlayContext();S.playMode='image';S.playModel='image-public';S.playPrompt='leaf';MODELS[0].raw.config.image_generation.provider='gemini';delete MODELS[0].raw.config.image_generation.responses;`);
 run(`acceptImageConversation({candidates:[{content:{role:'model',parts:[{text:'ready'},{inlineData:{mimeType:'image/png',data:'YWJj'},thoughtSignature:'opaque-signature'}]}}]},playPayload());ACT.playContinueImage();S.playPrompt='blue';`);
 const geminiHistory=run('playPayload()');assert.equal(geminiHistory.contents.length,3);assert.equal(geminiHistory.contents[1].parts[1].thoughtSignature,'opaque-signature');assert.equal(geminiHistory.contents[1].parts[1].inlineData.data,'YWJj');
 run(`S.role='admin';S.playUser='another-billing-user';`);assert.throws(()=>run('playPayload()'),/已失效/);
 run(`resetPlayContext();S.role='user';S.playPrompt='leaf';MODELS[0].raw.config.image_generation.provider='openai';MODELS[0].raw.config.image_generation.responses={tool_model:'priced-image-tool'};`);
 assert.equal(run('S.playImageConversation'),null);assert.equal(run('S.playContinue'),false);
 // A previous account's slow image response must not allocate a Blob or restore its output.
 let resolve;
 sandbox.__imageRequest=new Promise(r=>{resolve=r;});
 sandbox.AbortController=AbortController;
 run(`S.role='user';API.request=()=>__imageRequest;drawPlay=()=>{};redrawData=async()=>{};`);
 const pending=run('ACT.playRun()');
 run(`API.user={id:'other-user',role:'user'};++UI.playGeneration;S.playMeta=null;S.playOut='';`);
 resolve({headers:{get:()=> 'old-image-request'},json:async()=>({data:[{b64_json:'should-not-be-decoded'}]})});
 await pending;assert.equal(run('S.playMeta'),null);assert.equal(run('S.playOut'),'');assert.equal(run('S.playImages.length'),0);
 run(`S.role='admin';API.user={id:'admin-account',role:'admin'};S.playUser='first-user';S.playPrompt='leaf';`);
 sandbox.__imageRequest=new Promise(r=>{resolve=r;});
 const delegated=run('ACT.playRun()');
 run(`resetPlayContext();S.playUser='second-user';`);
 resolve({headers:{get:()=> 'old-delegated-image'},json:async()=>({id:'private-response',output:[{type:'image_generation_call',result:'should-not-be-decoded'}]})});
 await delegated;assert.equal(run('S.playImageConversation'),null);assert.equal(run('S.playImages.length'),0);assert.equal(run('S.playMeta'),null);
 // Simple configuration needs no registered specifications, and raw requests
 // cannot supply another account, model or gateway control fields.
 run(`resetPlayContext();S.role='user';API.user={id:'simple-user',role:'user'};S.playImageAPI='images';S.playMode='image';S.playModel='image-public';S.playPrompt='leaf';S.playImageCount='2';MODELS[0].raw.config.image_generation={mode:'passthrough',provider:'openai',price_micros:101,max_images:4};MODELS[0].desc='<script>alert(1)</script>\\nexample';`);
 const simple=run('playPayload()');assert.equal(simple.n,2);assert.equal(simple.size,undefined);assert.equal(simple.quality,undefined);
 assert.match(run('imageStartingPrice(MODELS[0])'),/\$0\.000152 \/ 张$/);
 assert.match(run('imagePriceTable(MODELS[0])'),/统一价格/);
 assert.match(run('modelInstructions(MODELS[0])'),/&lt;script&gt;/);
 assert.doesNotMatch(run('modelInstructions(MODELS[0])'),/<script>/);
 assert.match(run('imagePricingEditor(MODELS[0].raw.config.image_generation)'),/name="image_price"/);
 assert.doesNotMatch(run('imagePricingEditor(MODELS[0].raw.config.image_generation)'),/name="image_tool_model"|data-image-variant/);
 run(`ACT.playImageJSON();`);assert.equal(run('S.playRequestMode'),'json');
 run(`S.playRequestJSON=JSON.stringify({model:S.playModel,prompt:'blue',quality:'auto',vendor_options:{seed:3}});`);
 const raw=run('playPayload()');assert.equal(raw.quality,'auto');assert.equal(raw.vendor_options.seed,3);assert.equal(raw.protocol,'images');
 for(const body of [{model:'another-model',prompt:'x'},{user_id:'another-user',prompt:'x'},{channel_id:'other-channel',prompt:'x'},{stream:true,prompt:'x'},{protocol:'chat',prompt:'x'}]){
   run('S.playRequestJSON='+JSON.stringify(JSON.stringify(body)));assert.throws(()=>run('playPayload()'));
 }
 run(`resetPlayContext();S.playImageAPI='responses';S.playPrompt='leaf';S.playImageCount='1';`);
 const simpleResponse=run('playPayload()');assert.equal(simpleResponse.tools[0].model,undefined);assert.equal(simpleResponse.tools[0].size,undefined);
 run(`const native=playPayload();native.tools[0].model='user-chosen-tool';acceptImageConversation({id:'simple-id'},native);ACT.playContinueImage();S.playPrompt='blue';`);
 assert.equal(run('playPayload().tools[0].model'),'user-chosen-tool');assert.equal(run('playPayload().previous_response_id'),'simple-id');
 run(`S.playRequestJSON='private history';resetPlayContext();`);assert.equal(run('S.playRequestJSON'),'');assert.equal(run('S.playRequestMode'),'form');
 run(`MODELS[0].raw.config.image_generation.provider='gemini';S.playPrompt='leaf';`);
 assert.equal(run('playPayload().generationConfig.imageConfig'),undefined);
 assert.equal(run("onboardMissingPrice({mode:'create',purpose:'image',input:'5',output:'5',imagePrice:''})"),true);
 assert.equal(run("onboardMissingPrice({mode:'create',purpose:'image',imagePrice:'0.2'})"),false);
 console.log('PASS image pricing, Responses/Gemini conversation payloads, turn limits, stale account and delegated-user isolation');
}

async function modelsRoutingAndChannelsUx(){
 const {sandbox,run}=frontendVM();
 const calls=[];
 sandbox.__apiCall=(method,url,body)=>{
  calls.push([method,url,body]);
  if(url==='/api/channels/discover')return {total:1,items:['draft-upstream-model']};
  return {ok:true,item:{}};
 };
 run(`
  API.user={id:'ux-admin',role:'admin',name:'Admin',email:'admin@example.test'};
  ME='ux-admin';S.role='admin';S.page='models';UI.loadedRole='admin';
  Object.assign(API,{
   async identify(){return API.user;},
   async get(){return {items:[],model_health_hourly:[]};},
   async post(u,b){return __apiCall('POST',u,b);},
   async patch(u,b){
    if(u.includes('/channels/')&&u.includes('/keys/')){
     const parts=u.split('/');
     const ch=D.raw.channels.find(c=>c.id===parts[3]);
     const key=ch?.keys.find(k=>k.id===parts[5]);
     if(key&&b&&'enabled' in b)key.enabled=b.enabled;
    }
    return __apiCall('PATCH',u,b);
   },
   async delete(u){return __apiCall('DELETE',u,null);},
  });
  globalThis.FormData=class{getAll(){return ['stream','tools'];}};
  loadData=async()=>{D.rebuild();return true;};
  toast=()=>{};
  D.raw.groups=[{id:'g1',name:'default',rate_ppm:1000000,note:''}];
  D.raw.channels=[
   {id:'ch-oa-1',name:'OpenAI-1',protocol:'openai',base_url:'https://oa1.example/v1',enabled:true,status:'ok',keys:[{id:'k1',tail:'1111',enabled:true}],config:{category:'官方',available_models:['gpt-4o','img-oa'],guard:true,client_lock:'codex',upstream_client:'claude-code'}},
   {id:'ch-oa-2',name:'OpenAI-2',protocol:'openai',base_url:'https://oa2.example/v1',enabled:true,status:'ok',keys:[{id:'k2',tail:'2222',enabled:true}],config:{category:'中转',available_models:['img-oa']}},
   {id:'ch-gm-1',name:'Gemini-1',protocol:'gemini',base_url:'https://gm1.example',enabled:true,status:'ok',keys:[{id:'k3',tail:'3333',enabled:true}],config:{category:'官方',available_models:['img-gm']}},
   {id:'ch-an-1',name:'Anthropic-1',protocol:'anthropic',base_url:'https://an1.example',enabled:false,status:'off',keys:[{id:'k4',tail:'4444',enabled:true}],config:{category:'备用',available_models:['claude-4']}},
  ];
  D.raw.models=[
   {name:'gpt-4o',group_id:'g1',enabled:true,prices:{input:2000000,output:8000000,cache_read:500000,cache_write:2000000},capabilities:['stream'],config:{vendor:'openai',description:'Simple text'},routes:[[{channel_id:'ch-oa-1',upstream_model:'gpt-4o',weight:100}]]},
   {name:'img-oa',group_id:'g1',enabled:true,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{vendor:'openai',image_generation:{mode:'passthrough',provider:'openai',price_micros:100000,max_images:4}},routes:[[{channel_id:'ch-gm-1',upstream_model:'bad-proto-upstream',weight:100}]]},
   {name:'img-gm',group_id:'g1',enabled:true,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{vendor:'google',image_generation:{mode:'passthrough',provider:'gemini',price_micros:0,max_images:1}},routes:[[{channel_id:'ch-gm-1',upstream_model:'unlisted-upstream-id',weight:100}]]},
   {name:'free-noroute',group_id:'g1',enabled:true,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['stream'],config:{vendor:'other'},routes:[]},
   {name:'disabled-model',group_id:'g1',enabled:false,prices:{input:1000000,output:2000000,cache_read:0,cache_write:0},capabilities:['stream'],config:{vendor:'other'},routes:[]},
  ];
  D.rebuild();
 `);

 // P0-1 & P1-1: OV.model text vs OpenAI image vs Gemini image buttons, text-only fields, free_ok & conflict warning
 const newModelBody=run("OV.model({id:'new'}).body");
 assert.match(newModelBody,/data-text-only class="stack" >/);
 assert.match(newModelBody,/data-image-description hidden>/);
 assert.doesNotMatch(newModelBody,/data-act="imageDescription"/);
 assert.match(newModelBody,/data-init-route/);
 assert.match(newModelBody,/name="init_channel_id"/);

 const textEditBody=run("OV.model({id:'gpt-4o'}).body");
 assert.match(textEditBody,/data-free-confirm hidden/);
 assert.doesNotMatch(textEditBody,/data-act="imageDescription"/);

 const oaImgBody=run("OV.model({id:'img-oa'}).body");
 assert.match(oaImgBody,/data-text-only class="stack" hidden/);
 assert.match(oaImgBody,/data-act="imageDescription" data-api="images"/);
 assert.match(oaImgBody,/data-act="imageDescription" data-api="responses"/);
 assert.match(oaImgBody,/class="note warn"/);
 assert.match(oaImgBody,/Gemini-1/);
 assert.match(oaImgBody,/data-free-confirm hidden/);

 const gmImgBody=run("OV.model({id:'img-gm'}).body");
 assert.match(gmImgBody,/data-text-only class="stack" hidden/);
 assert.match(gmImgBody,/data-act="imageDescription" data-api="gemini"/);
 assert.doesNotMatch(gmImgBody,/data-api="responses"/);
 assert.match(gmImgBody,/data-free-confirm >/);
 assert.match(gmImgBody,/name="free_ok" value="yes" checked/);

 // P0-1: ACT.imageDescription error when text mode + deduplication when repeated
 assert.throws(()=>run("ACT.imageDescription({dataset:{api:'images'},closest:()=>({elements:{namedItem:n=>n==='image_provider'?{value:''}:null}})})"),/模型用途/);
 run(`globalThis.__descArea={value:''};
  const fakeForm={elements:{namedItem:n=>({image_provider:{value:'openai'},name:{value:'img-oa'},description:__descArea}[n]||null)}};
  ACT.imageDescription({dataset:{api:'images'},closest:()=>fakeForm});
  ACT.imageDescription({dataset:{api:'images'},closest:()=>fakeForm});
  ACT.imageDescription({dataset:{api:'responses'},closest:()=>fakeForm});`);
 assert.equal(run("(__descArea.value.match(/POST \\/v1\\/images\\/generations/g)||[]).length"),1,'duplicate example should not append twice');
 assert.equal(run("(__descArea.value.match(/POST \\/v1\\/responses/g)||[]).length"),1,'second distinct example appends');

 // P1-1: New model creation with optional initial route + editing preserves S.routeDirty
 calls.length=0;
 await run(`S.ov={type:'model',id:'new'};
  (()=>{const f={elements:{namedItem:n=>({name:{value:'one-step-model'},group_id:{value:'g1'},enabled:{value:'true'},vendor:{value:'openai'},description:{value:''},concurrency:{value:'50'},context_window:{value:'128000'},max_output_tokens:{value:'4096'},default_output_tokens:{value:''},input:{value:'1'},output:{value:'2'},cache_read:{value:'0'},cache_write:{value:'0'},init_channel_id:{value:'ch-oa-1'},init_upstream_model:{value:'gpt-4o'},init_weight:{value:'80'}}[n]||null)}};
  return FORM.modelDo(f);})()`);
 assert.equal(calls[0][0],'POST');
 assert.equal(calls[0][1],'/api/models');
 assert.deepEqual(JSON.parse(JSON.stringify(calls[0][2].routes)),[[{channel_id:'ch-oa-1',upstream_model:'gpt-4o',weight:80}]]);

 // Editing existing model preserves unsaved S.routeDirty & S.routeEdit
 run(`S.model='gpt-4o';S.routeEditModel='gpt-4o';S.routeEdit=[[{channel_id:'ch-oa-1',upstream_model:'edited-up',weight:55}]];S.routeDirty=true;S.ov={type:'model',id:'gpt-4o'};`);
 await run(`(()=>{const f={elements:{namedItem:n=>({name:{value:'gpt-4o'},group_id:{value:'g1'},enabled:{value:'true'},vendor:{value:'openai'},description:{value:'updated'},concurrency:{value:'50'},context_window:{value:'128000'},max_output_tokens:{value:'4096'},default_output_tokens:{value:''},input:{value:'2'},output:{value:'8'},cache_read:{value:'0'},cache_write:{value:'0'}}[n]||null)}};
  return FORM.modelDo(f);})()`);
 assert.equal(run('S.routeDirty'),true,'saving model metadata must preserve dirty route edits');
 assert.equal(run('S.routeEdit[0][0].weight'),55);

 // P0-3: Navigation interception when S.routeDirty is true
 run(`S.role='admin';S.page='models';S.model='gpt-4o';S.routeDirty=true;location.hash='#/admin/logs';`);
 await run('window.relayNavigate()');
 assert.equal(run('S.page'),'models','navigation blocked until confirmed');
 assert.equal(run('S.ov.type'),'confirm');
 assert.match(run('S.ov.title'),/放弃未保存的路由修改/);
 await run('ACT.confirmDo()');
 assert.equal(run('S.routeDirty'),false);
 assert.equal(run('S.page'),'logs');

 // P1-2: modelListItems multi-filter, setModelFilter, rtAddRow protocol awareness, testModel, modelDel
 run("S.page='models';S.modelListQuery='';");
 const listFor=flt=>run(`ACT.setModelFilter({dataset:{v:${JSON.stringify(flt)}}});modelListItems('gpt-4o')`);
 assert.match(listFor('all'),/img-oa/);
 assert.match(listFor('all'),/<span class="tag accent">生图<\/span>/);
 assert.doesNotMatch(listFor('text'),/data-id="img-oa"/);
 assert.match(listFor('text'),/data-id="gpt-4o"/);
 assert.match(listFor('image'),/data-id="img-oa"/);
 assert.doesNotMatch(listFor('image'),/data-id="gpt-4o"/);
 assert.match(listFor('noroute'),/data-id="free-noroute"/);
 assert.doesNotMatch(listFor('noroute'),/data-id="gpt-4o"/);
 assert.match(listFor('off'),/data-id="disabled-model"/);
 assert.doesNotMatch(listFor('off'),/data-id="gpt-4o"/);
 run("ACT.setModelFilter({dataset:{v:'all'}});");

 // Image model rtAddRow picks only matching provider channel and errors when none left
 run("S.model='img-oa';S.routeEditModel='';S.routeEdit=null;S.routeDirty=false;");
 run("ACT.rtAddRow({dataset:{i:'0'}});");
 assert.equal(run("S.routeEdit[0][1].channel_id"),'ch-oa-1','must select OpenAI channel, not Anthropic');
 run("ACT.rtAddRow({dataset:{i:'0'}});");
 assert.equal(run("S.routeEdit[0][2].channel_id"),'ch-oa-2');
 assert.throws(()=>run("ACT.rtAddRow({dataset:{i:'0'}});"),/没有未使用的 OpenAI 兼容 渠道/);
 run("S.routeDirty=false;S.routeEdit=null;S.routeEditModel='';");

 // testModel sets playMode ('text' vs 'image') and playModel
 run("ACT.testModel({dataset:{id:'gpt-4o'}});");
 assert.equal(run('S.playMode'),'text');
 assert.equal(run('S.playModel'),'gpt-4o');
 assert.equal(run('location.hash'),'#/admin/play');
 run("ACT.testModel({dataset:{id:'img-oa'}});");
 assert.equal(run('S.playMode'),'image');
 assert.equal(run('S.playModel'),'img-oa');

 // modelDel confirms and calls DELETE /api/models/{name}
 calls.length=0;
 run("S.model='gpt-4o';ACT.modelDel({dataset:{id:'gpt-4o'}});");
 assert.equal(run('S.ov.type'),'confirm');
 assert.match(run('S.ov.text'),/gpt-4o/);
 assert.match(run('S.ov.text'),/1 条路由/);
 await run('ACT.confirmDo()');
 assert.deepEqual(JSON.parse(JSON.stringify(calls[0])),['DELETE','/api/models/gpt-4o',null]);

 // P2-1: Channel protocol filter & status column policy consolidation
 run("S.page='channels';S.chFilter='all';S.chCat='all';S.chQuery='';S.chProto='all';");
 assert.equal(run('chRows().length'),4);
 run("S.chProto='gemini';");
 assert.deepEqual(JSON.parse(run('JSON.stringify(chRows().map(c=>c.id))')),['ch-gm-1']);
 run("S.chProto='all';");
 const chTbl=run('channelsTable()');
 assert.match(chTbl,/策略覆盖 ×3/);
 assert.match(chTbl,/>上线模型<\/button>/);

 // P2-2: Channel drawer dirty check, baseline key sync, unlisted bound routes & gotoModel
 run("openOv('channel','ch-gm-1');");
 const chBody=run('OV.channel().body');
 assert.match(chBody,/unlisted-upstream-id/);
 assert.match(chBody,/已上线 · 未在发现清单/);
 assert.match(chBody,/data-act="gotoModel" data-id="img-gm"/);
 // Unmodified draft closes immediately
 run('dismissOv();');
 assert.equal(run('S.ov'),null);
 // Toggling an existing key alone stays clean after baseline sync
 run("openOv('channel','ch-gm-1');");
 await run("ACT.setChKeyEnabled({dataset:{id:'ch-gm-1',keyId:'k3',enabled:'false'}});");
 assert.equal(run('isChannelDraftDirty()'),false,'server-persisted key toggle must not mark draft dirty');
 // Editing a field marks draft dirty and triggers confirm on dismissOv
 run("S.draft.name='已修改未保存';dismissOv();");
 assert.equal(run('S.ov.type'),'confirm');
 assert.match(run('S.ov.title'),/放弃未保存的渠道修改/);
 // Cancelling confirm returns to channel drawer
 run('dismissOv();');
 assert.equal(run('S.ov.type'),'channel');
 assert.equal(run('S.draft.name'),'已修改未保存');
 // gotoModel also checks dirty draft before jumping
 run("ACT.gotoModel({dataset:{id:'img-gm'}});");
 assert.equal(run('S.ov.type'),'confirm');
 await run('ACT.confirmDo()');
 assert.equal(run('S.ov'),null);
 assert.equal(run('S.model'),'img-gm');
 assert.equal(run('location.hash'),'#/admin/models');

 // P2-2: Existing channel draft with modified URL reuses stored key via /api/channels/discover + channel_id
 calls.length=0;
 run("openOv('channel','ch-oa-1');S.draft.url='https://new-draft.example/v1';");
 await run('ACT.testDraft()');
 assert.equal(calls[0][0],'POST');
 assert.equal(calls[0][1],'/api/channels/discover');
 assert.equal(calls[0][2].channel_id,'ch-oa-1');
 assert.equal(calls[0][2].base_url,'https://new-draft.example/v1');
 calls.length=0;
 await run('ACT.fetchModels()');
 assert.equal(calls[0][0],'POST');
 assert.equal(calls[0][1],'/api/channels/discover');
 assert.equal(calls[0][2].channel_id,'ch-oa-1');
 assert.equal(run("S.draft.avail.includes('draft-upstream-model')"),true);
 run('closeOv();');

 // P2-3: Onboard free clears imagePrice, obBatchFree & obBatchImagePrice work
 await run("openOnboardModal('ch-oa-2');");
 run("S.onboard.rows.push(buildOnboardRow('ch-oa-2','batch-new-1',true),buildOnboardRow('ch-oa-2','batch-new-2',true));");
 run("S.onboard.rows[1].purpose='image';S.onboard.rows[1].imagePrice='0.5';");
 await run("relayChange({dataset:{ob:'1.free'},checked:true});");
 assert.equal(run('S.onboard.rows[1].imagePrice'),'0','checking free must zero imagePrice too');
 assert.equal(run('S.onboard.rows[1].input'),'0');
 assert.equal(run('S.onboard.rows[1].output'),'0');
 run("S.onboard.rows[2].checked=true;S.onboard.rows[2].mode='create';S.onboard.rows[2].input='5';S.onboard.rows[2].output='9';");
 run('ACT.obBatchFree();');
 assert.equal(run('S.onboard.rows[2].free'),true);
 assert.equal(run('S.onboard.rows[2].input'),'0');
 assert.equal(run('S.onboard.rows[2].output'),'0');
 assert.equal(run('S.onboard.rows[2].imagePrice'),'0');
 run("ACT.obImagePurpose();S.onboard.batchImagePrice='0.25';ACT.obBatchImagePrice();");
 assert.equal(run('S.onboard.rows[1].imagePrice'),'0.25');
 assert.equal(run('S.onboard.rows[1].free'),false);
 assert.equal(run('S.onboard.rows[2].imagePrice'),'0.25');
 assert.equal(run('S.onboard.rows[2].free'),false);
 run('closeOv();');

 console.log('PASS P0/P1/P2 models, routing, channel draft discover/dirty-check and onboard batch tools');
}

async function adminDiagnosticsAndUserIsolation(){
 const {sandbox,run}=frontendVM();
 const detailCalls=[];
 sandbox.__detailCalls=detailCalls;
 run(`
  API.user={id:'u-admin',role:'admin',name:'Admin',email:'admin@example.test'};
  D.raw.users=[API.user,{id:'u-user',role:'user',name:'User',email:'user@example.test',enabled:true,balance_micros:1000000,reserved_micros:0}];
  D.raw.channels=[{id:'ch-1',name:'皮皮智绘',protocol:'openai',base_url:'https://img.example.test/v1',enabled:true,status:'ok',keys:[{id:'k1',tail:'1234',enabled:true}],config:{available_models:['image-1']}}];
  D.raw.models=[{name:'image-1',group_id:'g1',group_name:'default',enabled:true,available:true,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{vendor:'other',image_generation:{mode:'passthrough',provider:'openai',price_micros:1000000,max_images:4}},routes:[[{channel_id:'ch-1',upstream_model:'image-1',weight:100}]]}];
  D.raw.groups=[{id:'g1',name:'default',rate_ppm:1000000,note:'',spent_30d_micros:0}];
  D.errorHistory=[];
  D.rebuild();
  drawPlay=()=>{};redrawData=async()=>{};render=()=>{};
 `);

 // 1. Admin Playground error: captures x-request-id from failed /api/play, loads admin log detail, renders diagnostic box.
 sandbox.AbortController=AbortController;
 run(`
  S.role='admin';S.playMode='image';S.playModel='image-1';S.playPrompt='画一片叶子';S.playCh='ch-1';S.playUser='u-admin';
  API.request=async(path)=>{
    if(path==='/api/play'){
      const err=new Error('上游服务暂时异常（请求 ID：req-diag-1）');
      err.requestId='req-diag-1';
      throw err;
    }
    throw new Error('unexpected '+path);
  };
  API.get=async(path)=>{
    __detailCalls.push(path);
    return {
      item:{
        id:'req-diag-1',user_id:'u-admin',model:'image-1',protocol:'images',status:'uncertain',
        error_code:'invalid_image_response',error_message:'上游服务暂时异常（请求 ID：req-diag-1）',
        billed_micros:0,cost_micros:0,elapsed_ms:36000,ttfb_ms:36000,
        usage:{images:0,source:'undelivered',requires_review:true},
        price_snapshot:{billing_mode:'per_image',rate_ppm:1000000,image:{price_micros:1000000}},
        metadata:{
          upstream_error:'HTTP 200 图片响应校验失败：上游返回了远程图片 url，但未返回 b64_json',
          upstream_status:200,
          error_rule_name:'上游服务异常',
          response_body:{created:1,data:[{url:'[upstream]'}]}
        }
      },
      attempts:[{id:'a1',channel_id:'ch-1',status_code:200,error_code:'invalid_image_response',elapsed_ms:36000,cost_micros:0}]
    };
  };
 `);
 await run('ACT.playRun()');
 assert.equal(detailCalls[0],'/api/logs/req-diag-1');
 assert.equal(run('S.playMeta.id'),'req-diag-1');
 assert.equal(run('S.playMeta.channel'),'皮皮智绘');
 const adminPlayHtml=run('playView()');
 assert.match(adminPlayHtml,/data-testid="play-admin-error"/);
 assert.match(adminPlayHtml,/invalid_image_response/);
 assert.match(adminPlayHtml,/上游 HTTP 200/);
 assert.match(adminPlayHtml,/命中规则：上游服务异常/);
 assert.match(adminPlayHtml,/上游返回了远程图片 url/);
 assert.match(adminPlayHtml,/查看脱敏上游响应正文/);

 // 2. Admin OV.log displays metadata.upstream_error even when D.errorHistory is empty (keep_raw=false).
 run(`LOGS.push(D.log({
   id:'req-diag-1',user_id:'u-admin',model:'image-1',protocol:'images',status:'uncertain',
   error_code:'invalid_image_response',error_message:'上游服务暂时异常（请求 ID：req-diag-1）',
   billed_micros:0,cost_micros:0,elapsed_ms:36000,ttfb_ms:36000,created_at:new Date().toISOString(),
   usage:{images:0,source:'undelivered',requires_review:true},
   price_snapshot:{billing_mode:'per_image',rate_ppm:1000000,image:{price_micros:1000000}},
   metadata:{upstream_error:'HTTP 200 图片响应校验失败：上游返回了远程图片 url',upstream_status:200,error_rule_name:'上游服务异常',response_body:{data:[{url:'[upstream]'}]}}
 },[{id:'a1',channel_id:'ch-1',status_code:200,error_code:'invalid_image_response',elapsed_ms:36000,cost_micros:0}]));`);
 const adminLogHtml=run("OV.log({id:'req-diag-1'}).body");
 assert.match(adminLogHtml,/上游原始报错/);
 assert.match(adminLogHtml,/上游返回了远程图片 url/);
 assert.match(adminLogHtml,/上游 HTTP 200/);
 assert.match(adminLogHtml,/保存的响应正文（已脱敏）/);

 // 3. Ordinary user: Playground and OV.log NEVER show raw upstream errors or response_body.
 detailCalls.length=0;
 run(`
  API.user={id:'u-user',role:'user',name:'User',email:'user@example.test'};
  S.role='user';S.playMode='image';S.playModel='image-1';S.playPrompt='画一片叶子';
  API.get=async(path)=>{
    __detailCalls.push(path);
    return {
      item:{
        id:'req-diag-1',user_id:'u-user',model:'image-1',protocol:'images',status:'uncertain',
        error_code:'invalid_image_response',error_message:'上游服务暂时异常（请求 ID：req-diag-1）',
        billed_micros:0,elapsed_ms:36000,ttfb_ms:36000,
        usage:{images:0,source:'undelivered',requires_review:true},
        price_snapshot:{billing_mode:'per_image',rate_ppm:1000000,image:{price_micros:1000000}},
        metadata:{stream:false}
      },
      attempts:[]
    };
  };
 `);
 await run('ACT.playRun()');
 assert.equal(detailCalls[0],'/api/logs/req-diag-1?mode=mine');
 const userPlayHtml=run('playView()');
 assert.match(userPlayHtml,/上游服务暂时异常/);
 assert.doesNotMatch(userPlayHtml,/play-admin-error|上游原始错误|查看脱敏上游响应正文/);
 // Even if someone tampered with client state while in user role, playView still hides admin diag.
 run("S.playMeta.upstreamError='LEAKED';S.playMeta.responseBody={secret:1};");
 assert.doesNotMatch(run('playView()'),/play-admin-error|LEAKED/);
 const userLogHtml=run("OV.log({id:'req-diag-1'}).body");
 assert.match(userLogHtml,/返回给客户端/);
 assert.doesNotMatch(userLogHtml,/上游原始报错|上游返回了远程图片 url|保存的响应正文/);

 console.log('PASS admin upstream raw diagnostics and ordinary user error isolation');
}

async function channelModelSyncAndOffboard(){
 const {sandbox,run}=frontendVM();
 const calls=[];
 sandbox.__calls=calls;
 run(`
  API.user={id:'u-admin',role:'admin',name:'Admin',email:'admin@example.test'};
  D.settings={site:{name:'CenterAI',timezone:'Asia/Shanghai',alert_down:true,model_refresh_prune:false,model_refresh_disable_empty:true}};
  D.raw.users=[{id:'u-admin',name:'Admin',email:'admin@example.test',role:'admin',enabled:true,balance_micros:0,reserved_micros:0,concurrency:6,budget_micros:0,notify_below_micros:0}];
  D.raw.groups=[{id:'g1',name:'default',rate_ppm:1000000,note:''}];
  D.raw.channels=[
   {id:'c1',name:'测试渠道',protocol:'openai',base_url:'https://ch.example/v1',enabled:true,status:'ok',keys:[{id:'k1',tail:'1111',enabled:true}],config:{category:'中转',available_models:['keep-m','dropped-m','unbound-old'],auto_prune_models:null}},
  ];
  D.raw.models=[
   {name:'keep-m',group_id:'g1',enabled:true,prices:{input:1000,output:2000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:'c1',upstream_model:'keep-m',weight:100}]],config:{vendor:'openai',listed:true}},
   {name:'dropped-m',group_id:'g1',enabled:true,prices:{input:1000,output:2000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:'c1',upstream_model:'dropped-m',weight:100}]],config:{vendor:'openai',listed:true}},
  ];
  D.raw.jobs=[
   {name:'channel_health',every_seconds:300,enabled:true,config:{}},
   {name:'model_refresh',every_seconds:3600,enabled:true,config:{}},
  ];
  ME='u-admin';S.role='admin';S.page='channels';D.rebuild();
  API.post=async(p,b)=>{
   __calls.push(['POST',p,b||null]);
   if(p==='/api/channels/c1/models'){
    const updated={...D.raw.channels[0],config:{...D.raw.channels[0].config,available_models:['keep-m','brand-new']}};
    return {item:updated,discovered_models:['keep-m','brand-new']};
   }
   if(p==='/api/channels/c1/offboard'){
    const ups=new Set(b?.upstream_models||[]);
    const items=[];
    for(const m of D.raw.models){
      const has=m.routes.flat().some(r=>r.channel_id==='c1'&&ups.has(r.upstream_model));
      if(has)items.push({...m,enabled:false,routes:[]});
    }
    return {removed_routes:items.length,affected_models:items.map(m=>m.name),disabled_models:items.map(m=>m.name),removed_upstream_models:[...ups],items,channel:D.raw.channels[0]};
   }
   if(p==='/api/settings/site'){
    Object.assign(D.settings.site,b||{});
    return {item:D.settings.site};
   }
   return {ok:true};
  };
  API.patch=async(p,b)=>{__calls.push(['PATCH',p,b||null]);return {item:b};};
  let __redrawCount=0;
  redrawData=async()=>{__redrawCount++;};
 `);

 // 1. Channels page exposes model sync settings button & tasks page routes model_refresh settings to modelSyncSettings
 assert.match(run('pChannels().act'),/data-t="modelSyncSettings"/);
 run("S.page='tasks';");
 assert.match(run('pTasks().body'),/data-t="modelSyncSettings" data-id="model_refresh"/);
 assert.match(run('pTasks().body'),/仅更新清单/);

 // 2. Re-fetching models in channel drawer REPLACES avail (removes dropped-m and unbound-old) without falsely marking draft dirty
 run("S.page='channels';openOv('channel','c1');");
 await run('ACT.fetchModels()');
 assert.deepEqual(JSON.parse(run('JSON.stringify(S.draft.avail)')),['keep-m','brand-new']);
 assert.equal(run('isChannelDraftDirty()'),false,'persisted /models refresh must sync draft baseline');
 const chHtml=run('OV.channel().body');
 assert.match(chHtml,/data-offline-bar="1"/);
 assert.match(chHtml,/data-act="pruneChannelOffline"/);
 assert.match(chHtml,/data-act="offboardModel" data-id="c1" data-up="dropped-m"/);
 assert.match(chHtml,/data-act="offboardModel" data-id="c1" data-up="keep-m"/);

 // 3. Clicking offboardModel confirms, posts to /api/channels/c1/offboard, and updates state locally without full redrawData()
 calls.length=0;
 run("ACT.offboardModel({dataset:{id:'c1',up:'dropped-m'}});");
 assert.equal(run('S.ov.type'),'confirm');
 assert.match(run('OV.confirm(S.ov).body'),/dropped-m/);
 assert.match(run('OV.confirm(S.ov).body'),/自动停用/);
 await run('ACT.confirmDo()');
 assert.equal(calls[0][0],'POST');
 assert.equal(calls[0][1],'/api/channels/c1/offboard');
 assert.deepEqual(JSON.parse(JSON.stringify(calls[0][2])),{upstream_models:['dropped-m'],disable_empty_models:true});
 assert.equal(run('__redrawCount'),0,'manual offboard must update local state directly instead of firing 20+ redrawData calls');
 assert.equal(run("MODELS.find(m=>m.name==='dropped-m').enabled"),false);
 assert.equal(run("MODELS.find(m=>m.name==='dropped-m').routes.length"),0);

 // 4. Clicking pruneChannelOffline posts missing upstream models to /api/channels/c1/offboard without redrawData()
 calls.length=0;
 run("D.raw.models.push({name:'dropped-m2',group_id:'g1',enabled:true,prices:{input:1000,output:2000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:'c1',upstream_model:'dropped-m2',weight:100}]],config:{vendor:'openai',listed:true}});D.rebuild();");
 run("ACT.pruneChannelOffline({dataset:{id:'c1'}});");
 assert.equal(run('S.ov.type'),'confirm');
 await run('ACT.confirmDo()');
 assert.equal(calls[0][0],'POST');
 assert.equal(calls[0][1],'/api/channels/c1/offboard');
 assert.deepEqual(JSON.parse(JSON.stringify(calls[0][2])),{upstream_models:['dropped-m2'],disable_empty_models:true});
 assert.equal(run('__redrawCount'),0);

 // 5. Channel Advanced Settings exposes autoPruneSel and serializes auto_prune_models
 run("S.ov={type:'channel',id:'c1',tab:'advanced'};S.draft.autoPruneSel='off';");
 assert.match(run('OV.channel().body'),/data-bind="autoPruneSel"/);
 assert.equal(run('channelPayload(S.draft).config.auto_prune_models'),false);
 run('closeOv();');

 // 6. Onboard modal includes bound-but-offline rows and removes stale unbound rows on obFetch without redrawData()
 run("D.raw.models.find(m=>m.name==='dropped-m').routes=[[{channel_id:'c1',upstream_model:'dropped-m',weight:100}]];D.raw.models.find(m=>m.name==='dropped-m').enabled=true;D.rebuild();");
 await run("openOnboardModal('c1');");
 assert.equal(run("S.onboard.rows.some(r=>r.upstream==='dropped-m'&&r.offline===true&&r.alreadyBound===true)"),true);
 const obHtml=run('OV.onboard().body');
 assert.match(obHtml,/上游已下线/);
 assert.match(obHtml,/data-act="offboardModel" data-id="c1" data-up="dropped-m"/);
 assert.match(obHtml,/data-act="pruneChannelOffline"/);
 run("S.onboard.rows.push(buildOnboardRow('c1','stale-unbound',true));");
 await run('ACT.obFetch()');
 assert.equal(run('__redrawCount'),0,'obFetch must update channel in-place without full redrawData');
 assert.equal(run("S.onboard.rows.some(r=>r.upstream==='stale-unbound')"),false,'obFetch must remove dropped unbound models');
 assert.equal(run("S.onboard.rows.some(r=>r.upstream==='dropped-m'&&r.offline===true)"),true);
 run('closeOv();');

 // 7. modelSyncSettings modal & form save job interval + site prune flags
 calls.length=0;
 const syncModal=run('OV.modelSyncSettings({id:"model_refresh"})');
 assert.match(syncModal.body,/name="every_seconds"[^>]*value="3600"/);
 assert.match(syncModal.body,/name="model_refresh_prune"/);
 assert.match(syncModal.body,/name="model_refresh_disable_empty" checked/);
 await run(`FORM.modelSyncSettingsDo({elements:{namedItem:n=>({job_id:{value:'model_refresh'},every_seconds:{value:'600'},enabled:{checked:true},model_refresh_prune:{checked:true},model_refresh_disable_empty:{checked:false}})[n]}})`);
 assert.equal(calls[0][0],'PATCH');
 assert.equal(calls[0][1],'/api/jobs/model_refresh');
 assert.deepEqual(JSON.parse(JSON.stringify(calls[0][2])),{enabled:true,every_seconds:600});
 assert.equal(calls[1][0],'POST');
 assert.equal(calls[1][1],'/api/settings/site');
 assert.equal(calls[1][2].model_refresh_prune,true);
 assert.equal(calls[1][2].model_refresh_disable_empty,false);
 assert.equal(calls[1][2].alert_down,true);

 console.log('PASS channel model sync settings, re-fetch replacement, and manual/batch offboard');
}

async function logConversationViewer(){
 const {run}=frontendVM();
 run(`
  API.user={id:'u-admin',role:'admin',name:'Admin',email:'admin@example.test'};
  D.settings={site:{name:'CenterAI',timezone:'Asia/Shanghai'}};
  D.raw.users=[{id:'u-admin',name:'Admin',email:'admin@example.test',role:'admin',enabled:true,balance_micros:0,reserved_micros:0,concurrency:6,budget_micros:0,notify_below_micros:0}];
  D.raw.groups=[{id:'g1',name:'default',rate_ppm:1000000,note:''}];
  D.raw.channels=[{id:'c1',name:'Ch1',protocol:'openai',base_url:'https://a.example/v1',enabled:true,status:'ok',keys:[],config:{available_models:['m1']}}];
  D.raw.models=[{name:'m1',group_id:'g1',enabled:true,prices:{input:1000,output:2000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[],config:{vendor:'openai',listed:true}}];
  ME='u-admin';S.role='admin';S.logBodyView='chat';D.rebuild();
  const base=(id,proto,req,res)=>D.log({
    id,user_id:'u-admin',model:'m1',protocol:proto,status:'succeeded',
    billed_micros:10,cost_micros:5,elapsed_ms:500,ttfb_ms:100,created_at:new Date().toISOString(),
    usage:{tokens:{input_tokens:10,output_tokens:20}},
    price_snapshot:{prices:{input:1000,output:2000,cache_read:0,cache_write:0},rate_ppm:1000000},
    metadata:{stream:true,request_body:req,response_body:res}
  },[{id:'a1',channel_id:'c1',status_code:200,elapsed_ms:500,cost_micros:5}]);
  LOGS.push(
    base('log-chat-sse','chat',{
      model:'m1',temperature:0.3,
      tools:[{type:'function',function:{name:'get_weather',description:'查询城市天气'}}],
      messages:[
        {role:'system',content:'你是一个助手。'},
        {role:'user',content:'北京天气<script>alert(1)</script>怎么样？'},
        {role:'assistant',tool_calls:[{id:'call_1',type:'function',function:{name:'get_weather',arguments:'{"city":"Beijing"}'}}]},
        {role:'tool',tool_call_id:'call_1',name:'get_weather',content:'{"temp":22}'}
      ]
    },{
      format:'sse',truncated:false,
      events:[
        {choices:[{delta:{reasoning_content:'先看天气数据'}}]},
        {choices:[{delta:{content:'北京今天 '}}]},
        {choices:[{delta:{content:'22℃ 晴朗。'},finish_reason:'stop'}]}
      ]
    }),
    base('log-anthropic-sse','messages',{
      model:'m1',system:'只用中文回答',
      messages:[{role:'user',content:[{type:'text',text:'帮我查订单'}]}]
    },{
      format:'sse',truncated:false,
      events:[
        {type:'content_block_start',index:0,content_block:{type:'thinking',thinking:''}},
        {type:'content_block_delta',index:0,delta:{type:'thinking_delta',thinking:'需要调用查单工具'}},
        {type:'content_block_start',index:1,content_block:{type:'tool_use',id:'tu_9',name:'query_order',input:{}}},
        {type:'content_block_delta',index:1,delta:{type:'input_json_delta',partial_json:'{"order_id":"A100"}'}},
        {type:'message_delta',delta:{stop_reason:'tool_use'}}
      ]
    }),
    base('log-responses','responses',{
      model:'m1',instructions:'简洁回复',reasoning:{effort:'max',summary:'detailed'},
      input:[{role:'user',content:[{type:'input_text',text:'你好 Responses'}]}]
    },{
      output:[{type:'message',content:[{type:'output_text',text:'Responses 回复成功'}]}],status:'completed'
    }),
    base('log-gemini','gemini',{
      systemInstruction:{parts:[{text:'Gemini 系统提示'}]},
      generationConfig:{thinkingConfig:{thinkingLevel:'LOW'}},
      contents:[{role:'user',parts:[{text:'查一下东京时间'}]}]
    },{
      candidates:[{finishReason:'STOP',content:{parts:[{thought:true,text:'思考东京时区'},{functionCall:{name:'get_time',args:{tz:'Asia/Tokyo'}}}]}}]
    }),
    base('log-legacy-omitted','responses',{omitted:'body_over_64KiB',truncated:true},{
      format:'sse',truncated:true,events:[{type:'response.output_text.delta',delta:'部分流式输出'}]
    }),
    base('log-partial-2mib','chat',{
      _truncated:true,reasoning_effort:'high',
      messages:[{role:'user',content:'保留的完整前段消息…[truncated]'}]
    },{
      _truncated:true,choices:[{message:{content:'保留的响应前段…[truncated]'},finish_reason:'stop'}]
    })
  );
 `);

 // 0. Reasoning effort column in logsTable + search + detail grid
 const tableHtml=run("logsTable()");
 assert.match(tableHtml,/<th>推理级别<\/th>/);
 assert.match(tableHtml,/>max<\/span>/);
 assert.match(tableHtml,/>low<\/span>/);
 assert.match(tableHtml,/>high<\/span>/);
 assert.match(run("OV.log({id:'log-responses'}).body"),/推理级别.*max/);
 assert.match(run("OV.log({id:'log-legacy-omitted'}).body"),/旧版 64 KiB 上限时已被省略/);
 assert.match(run("OV.log({id:'log-legacy-omitted'}).body"),/部分流式输出/);
 assert.match(run("OV.log({id:'log-partial-2mib'}).body"),/超过 2 MiB 保护上限/);
 assert.match(run("OV.log({id:'log-partial-2mib'}).body"),/保留的完整前段消息/);
 assert.match(run("OV.log({id:'log-partial-2mib'}).body"),/保留的响应前段/);

 // 0b. logSt distinguishes $0 undelivered uncertain rows from billed estimate review rows
 assert.match(
   run("logSt(D.log({id:'u-zero',user_id:'u-admin',model:'m1',protocol:'responses',status:'uncertain',billed_micros:0,cost_micros:0,elapsed_ms:100000,created_at:new Date().toISOString(),usage:{source:'undelivered',requires_review:true},error_code:'client_disconnected',price_snapshot:{},metadata:{stream:true}},[]))"),
   /st-off.*未送达 · \$0/
 );
 assert.match(
   run("logSt(D.log({id:'u-billed',user_id:'u-admin',model:'m1',protocol:'responses',status:'uncertain',billed_micros:42000,cost_micros:0,elapsed_ms:120000,created_at:new Date().toISOString(),usage:{source:'delivered_estimate',requires_review:true},error_code:'upstream_timeout',price_snapshot:{},metadata:{stream:true}},[]))"),
   /st-warning.*结算待核查/
 );
 assert.match(
   run("logSt(D.log({id:'u-reviewed',user_id:'u-admin',model:'m1',protocol:'responses',status:'uncertain',reviewed_at:new Date().toISOString(),billed_micros:42000,cost_micros:0,elapsed_ms:120000,created_at:new Date().toISOString(),usage:{source:'delivered_estimate',requires_review:true},price_snapshot:{},metadata:{stream:true}},[]))"),
   /st-off.*结算已核查/
 );

 // 1. Chat + SSE + tools + XSS escaping
 const chatHtml=run("OV.log({id:'log-chat-sse'}).body");
 assert.match(chatHtml,/对话与内容（已脱敏）/);
 assert.match(chatHtml,/已声明 1 个工具/);
 assert.match(chatHtml,/get_weather/);
 assert.match(chatHtml,/先看天气数据/);
 assert.match(chatHtml,/北京今天 22℃ 晴朗。/);
 assert.match(chatHtml,/&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
 assert.doesNotMatch(chatHtml,/<script>alert\(1\)<\/script>/);
 assert.match(chatHtml,/已做基础脱敏留存/);

 // 2. Anthropic SSE thinking + tool_use reconstruction
 const anthHtml=run("OV.log({id:'log-anthropic-sse'}).body");
 assert.match(anthHtml,/需要调用查单工具/);
 assert.match(anthHtml,/query_order/);
 assert.match(anthHtml,/A100/);

 // 3. Responses JSON
 const respHtml=run("OV.log({id:'log-responses'}).body");
 assert.match(respHtml,/你好 Responses/);
 assert.match(respHtml,/Responses 回复成功/);

 // 4. Gemini thought + functionCall
 const gemHtml=run("OV.log({id:'log-gemini'}).body");
 assert.match(gemHtml,/Gemini 系统提示/);
 assert.match(gemHtml,/思考东京时区/);
 assert.match(gemHtml,/get_time/);
 assert.match(gemHtml,/Asia\/Tokyo/);

 // 5. Toggle to raw JSON view works; ordinary user sees none of it
 run("ACT.logBodyMode({dataset:{v:'json'}});");
 assert.equal(run('S.logBodyView'),'json');
 assert.match(run("OV.log({id:'log-chat-sse'}).body"),/data-act="copyLogBody"/);
 run("S.role='user';");
 assert.doesNotMatch(run("OV.log({id:'log-chat-sse'}).body"),/北京今天|get_weather|对话与内容/);

 console.log('PASS AxonHub-style log conversation, thinking, and tool-call viewer across all protocols');
}

async function bilingualI18nAndCodeBasedLogic(){
 const {sandbox,run}=frontendVM();
 const prefSaves=[];
 sandbox.__prefSaves=prefSaves;
 run(`
  API.user={id:'u-admin',role:'admin',name:'Admin',email:'admin@example.test'};
  D.settings={site:{name:'CenterAI',timezone:'Asia/Shanghai'}};
  D.raw.users=[{id:'u-admin',name:'Admin',email:'admin@example.test',role:'admin',enabled:true,balance_micros:10000000,reserved_micros:0,concurrency:6,budget_micros:0,notify_below_micros:0}];
  D.raw.groups=[{id:'g1',name:'default',rate_ppm:1000000,note:''}];
  D.raw.channels=[{id:'c1',name:'OpenAI',protocol:'openai',base_url:'https://a.example/v1',enabled:true,status:'ok',keys:[{id:'k1',tail:'1111',enabled:true}],config:{category:'Relay',available_models:['gpt-4o']}}];
  D.raw.models=[{name:'gpt-4o',group_id:'g1',enabled:true,prices:{input:1000,output:2000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:'c1',upstream_model:'gpt-4o',weight:100}]],config:{vendor:'openai',listed:true}}];
  D.raw.announcements=[{id:'a1',title:'Maintenance',body:'Tonight',level:'info',audience:'all',pinned:true,enabled:true,created_at:new Date().toISOString()}];
  D.raw.jobs=[{name:'channel_health',every_seconds:300,enabled:true,config:{}},{name:'model_refresh',every_seconds:3600,enabled:true,config:{}}];
  ME='u-admin';S.role='admin';S.page='channels';D.rebuild();
  API.post=async(p,b)=>{__prefSaves.push([p,b]);return {item:b};};
 `);

 // 1. Default zh-CN passes strings through untouched
 assert.equal(run('I18N.lang'),'zh-CN');
 assert.equal(run('I18N.text("渠道")'),'渠道');

 // 2. Toggle to English updates document.lang, persists preference, and translates UI & structured error codes
 await run('ACT.toggleLang()');
 assert.equal(run('I18N.lang'),'en');
 assert.equal(run('document.documentElement.lang'),'en');
 assert.equal(prefSaves[0][0],'/api/preferences');
 assert.equal(prefSaves[0][1].style.lang,'en');
 assert.equal(run('I18N.text("渠道")'),'Channels');
 assert.equal(run('I18N.text("已上线 3 个")'),'3 onboarded');
 assert.equal(run('I18N.text("第 1–20 条，共 45 条")'),'Showing 1–20 of 45');
 assert.equal(run('I18N.text("每 10 分钟")'),'Every 10 min');
 assert.match(run('I18N.html(side())'),/Channels/);
 assert.match(run('I18N.html(side())'),/Models &amp; Routing|Models & Routing/);
 assert.match(run('I18N.html(side())'),/Request Logs/);

 // 3. Structured error.code translates cleanly in English while preserving requestId
 const errMsg=run("(() => { const e = new RelayError('没有可用渠道', 503, 'no_available_channel'); e.requestId = 'req-99'; return ferror(e); })()");
 assert.equal(errMsg,'No available upstream channel for this model (Request ID: req-99)');

 // 4. User content inside <pre>, <code>, <textarea> is NEVER altered by I18N.html
 const preserved=run("I18N.html('<div><span>渠道</span><pre>渠道原文不翻译</pre><code>调用日志</code></div>')");
 assert.match(preserved,/<span>Channels<\/span>/);
 assert.match(preserved,/<pre>渠道原文不翻译<\/pre>/);
 assert.match(preserved,/<code>调用日志<\/code>/);

 // 5. Code-based business logic works identically regardless of language (announcement audience, error rule mode, ledger filter)
 assert.equal(run("ANNOUNCES[0].toCode"),'all');
 assert.match(run("S.role='user';S.page='usage';banner()"),/Maintenance/);
 const errCfg=run("errorConfig({elements:{namedItem:n=>({kind:{value:'keyword'},match:{value:'rate limit'},reply:{value:'slow down'},keepId:{value:'yes'}})[n]}})");
 assert.equal(errCfg.mode,'keyword');
 run("S.role='admin';S.page='channels';");

 // 6. Toggle back to zh-CN
 await run('ACT.toggleLang()');
 assert.equal(run('I18N.lang'),'zh-CN');
 assert.equal(run('document.documentElement.lang'),'zh-CN');

 // 7. Mobile slide-out sidebar drawer state & markup
 assert.match(run('topBar("渠道")'),/data-act="toggleNav"/);
 assert.match(run('side()'),/class="side-scrim"/);
 assert.match(run('side()'),/id="main-side"/);
 assert.match(run('side()'),/data-act="closeNav"/);
 assert.equal(run('S.navOpen'),false);
 run('ACT.toggleNav()');
 assert.equal(run('S.navOpen'),true);
 assert.match(run('side()'),/class="side open"/);
 run('ACT.closeNav()');
 assert.equal(run('S.navOpen'),false);

 console.log('PASS bilingual zh-CN/en i18n, error code translation, content protection, and code-based logic');
}
