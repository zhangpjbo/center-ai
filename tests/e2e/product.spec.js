const {test,expect}=require('@playwright/test');
const {randomBytes}=require('node:crypto');
// Failure-only timing evidence excludes credentials, bodies, query strings and headers.
let networkEvidence;
test.beforeEach(()=>{networkEvidence={rows:[],active:new Map(),watched:new Set(),cleanup:[]};});
function watchNetwork(page){
  const evidence=networkEvidence,context=page.context();
  if(evidence.watched.has(context))return;evidence.watched.add(context);
  const started=request=>{const path=new URL(request.url()).pathname;if(path.startsWith('/api/'))evidence.active.set(request,{path,method:request.method(),started:Date.now()});};
  const finished=async request=>{const item=evidence.active.get(request);if(!item)return;evidence.active.delete(request);const response=await request.response();evidence.rows.push({...item,status:response?.status(),elapsed:Date.now()-item.started});};
  const failed=request=>{const item=evidence.active.get(request);if(item){evidence.rows.push({...item,error:request.failure()?.errorText,elapsed:Date.now()-item.started});evidence.active.delete(request);}};
  context.on('request',started);context.on('requestfinished',finished);context.on('requestfailed',failed);
  evidence.cleanup.push(()=>{context.off('request',started);context.off('requestfinished',finished);context.off('requestfailed',failed);});
}
test.afterEach(async({},info)=>{
  const evidence=networkEvidence;
  if(info.status!==info.expectedStatus)await info.attach('api-timings',{body:Buffer.from(JSON.stringify({completed:evidence.rows,pending:[...evidence.active.values()].map(item=>({...item,elapsed:Date.now()-item.started}))},null,2)),contentType:'application/json'});
  evidence.cleanup.forEach(stop=>stop());
});
async function login(page,email,password){
  watchNetwork(page);
  await page.goto('/');
  await page.locator('form[data-form=loginDo] [name=email]').fill(email);
  await page.locator('form[data-form=loginDo] [name=password]').fill(password);
  await page.locator('form[data-form=loginDo] button[type=submit]').click();
  await expect(page.locator('form[data-form=loginDo]')).toHaveCount(0);
}
async function openMobileNav(page){
  const toggle=page.locator('[data-act=toggleNav]');
  if(await toggle.isVisible()){
    const side=page.locator('#main-side');
    if(!await side.evaluate(el=>el.classList.contains('open'))){
      await toggle.click();
      await expect(side).toHaveClass(/\bopen\b/);
    }
  }
}
async function navigate(page,path,title){
  await openMobileNav(page);
  await page.locator(`a[href="#/${path}"]`).first().click();
  if(title)await expect(page.getByRole('heading',{name:title,exact:true}).first()).toBeVisible();
}
async function submitOverlay(page){
  await page.locator('#overlay button[form=ovf]').click();
  await expect(page.locator('#ovf')).toHaveCount(0);
}
async function getApi(page,path){
  const response=await page.request.get(path);
  expect(response.status()).toBe(200);
  return response.json();
}

test('管理员实际配置 → 用户创建 Key → 真实流式调试 → 日志账本与权限',async({page,browser})=>{
  // Public HTTP origins expose getRandomValues but not randomUUID.
  await page.addInitScript(()=>Object.defineProperty(Crypto.prototype,'randomUUID',{value:undefined,configurable:true}));
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  await navigate(page,'admin/channels','渠道');
  await page.locator('[data-act=openOv][data-t=channel][data-id=new]').click();
  await page.locator('[data-bind=name]').fill('本地验收渠道');
  await page.locator('[data-bind=url]').fill(process.env.MOCK_UPSTREAM_URL);
  await page.locator('[data-bind=newKey]').fill('local-fixture-upstream-only');
  await page.locator('[data-act=addKey]').click();
  await page.locator('[data-act=fetchModels]').click();
  await expect(page.locator('#overlay .mrow').filter({hasText:'fixture-chat'})).toBeVisible();
  await page.locator('[data-act=saveChOnboard]').click();
  const onboard=page.locator('#overlay tr').filter({has:page.getByText('fixture-chat',{exact:true})});
  await onboard.locator('[data-ob$=".publicName"]').fill('public-browser');
  await onboard.locator('[data-ob$=".checked"]').check();
  await onboard.locator('[data-ob$=".input"]').fill('1');
  await onboard.locator('[data-ob$=".output"]').fill('2');
  await expect(onboard.locator('[data-ob$=".input"]')).toHaveValue('1');
  await expect(onboard.locator('[data-ob$=".output"]')).toHaveValue('2');
  await page.locator('[data-act=obSubmit]').click();
  await expect(page.locator('[data-act=obSubmit]')).toHaveCount(0);
  expect((await getApi(page,'/api/models/public-browser')).item.prices).toEqual({input:1000000,output:2000000,cache_read:1000000,cache_write:1000000});
  await navigate(page,'admin/models','模型与路由');
  await page.locator('[data-act=pickModel][data-id="public-browser"]').click();
  await expect(page.getByRole('heading',{name:'public-browser',exact:true})).toBeVisible();
  await expect(page.locator('[data-rt="0.0.upstream_model"]')).toHaveValue('fixture-chat');

  await navigate(page,'admin/users','用户');
  await page.getByRole('button',{name:'添加用户',exact:true}).click();
  const userPassword=randomBytes(18).toString('base64url');
  const userForm=page.locator('form[data-form=userDo]');
  await userForm.locator('[name=name]').fill('浏览器用户');
  await userForm.locator('[name=email]').fill('browser@example.test');
  await userForm.locator('[name=password]').fill(userPassword);
  await submitOverlay(page);
  const userRow=page.locator('tr').filter({has:page.getByText('browser@example.test',{exact:true})});
  await userRow.getByRole('button',{name:'充值',exact:true}).click();
  await page.locator('form[data-form=topupDo] [name=amt]').fill('1');
  await page.locator('form[data-form=topupDo] [name=note]').fill('本地验收入账');
  await submitOverlay(page);

  const userContext=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN'});
  const userPage=await userContext.newPage();
  userPage.on('pageerror',error=>errors.push(error.message));
  await login(userPage,'browser@example.test',userPassword);
  await navigate(userPage,'user/keys','我的密钥');
  await userPage.locator('[data-act=openOv][data-t=newKey]').click();
  await userPage.locator('form[data-form=keyDo] [name=name]').fill('验收客户端');
  await userPage.locator('#overlay button[form=ovf]').click();
  const token=await userPage.getByTestId('created-key').innerText();
  expect(token.startsWith('sk-relay-')).toBeTruthy();
  await userPage.getByRole('button',{name:'我已保存'}).click();
  await expect(userPage.getByTestId('created-key')).toHaveCount(0);
  const listed=await getApi(userPage,'/api/keys');
  expect(JSON.stringify(listed).includes(token)).toBeFalsy();
  const denied=await userPage.request.get('/api/channels');
  expect(denied.status()).toBe(403);

  // Admin's real debug UI can explicitly bill this user; it does not borrow another user's key.
  await navigate(userPage,'user/play','调试台');
  await userPage.locator('[data-sel=playModel]').selectOption('public-browser');
  await userPage.locator('[data-keep=playPrompt]').fill('你好，验证流式用量。');
  await userPage.locator('[data-act=playRun]').click();
  await expect(userPage.locator('#play-out')).toContainText('本地上游验证成功。');
  await expect.poll(async()=> (await getApi(userPage,'/api/wallet')).wallet.reserved_micros).toBe(0);
  await expect.poll(async()=> (await getApi(userPage,'/api/wallet')).wallet.balance_micros).toBe(999980);

  // Use the one-time key against the same real gateway and verify a second exact charge.
  const relay=await userPage.request.post('/v1/chat/completions',{headers:{Authorization:`Bearer ${token}`},data:{model:'public-browser',messages:[{role:'user',content:'api check'}],max_tokens:32}});
  expect(relay.status()).toBe(200);
  expect((await relay.json()).choices[0].message.content).toBe('本地上游验证成功。');
  await userPage.reload();
  await navigate(userPage,'user/logs','调用日志');
  const ownRows=userPage.locator('#tbl tbody tr').filter({hasText:'public-browser'});
  await expect(ownRows).toHaveCount(2);
  await expect(ownRows.getByText('流式',{exact:true})).toHaveCount(1);
  await expect(ownRows.getByText('非流式',{exact:true})).toHaveCount(1);
  await userPage.locator('[data-sel=logStream]').selectOption('false');
  await expect(ownRows).toHaveCount(1);
  await expect(userPage.getByRole('button',{name:'结算核查队列'})).toHaveCount(0);
  await navigate(userPage,'user/wallet','我的钱包');
  await expect(userPage.getByText('本地验收入账',{exact:true})).toBeVisible();
  const wallet=await getApi(userPage,'/api/wallet');
  expect(wallet.wallet.balance_micros).toBe(999960);
  const stats=await getApi(userPage,'/api/stats');
  expect(stats.summary.requests).toBe(2);
  expect(stats.summary.input_tokens).toBe(20);
  expect(stats.summary.billed_micros).toBe(40);

  await userPage.locator('[data-act=logout]').click();
  await expect(userPage.locator('form[data-form=loginDo]')).toBeVisible();
  expect((await userPage.request.get('/api/wallet')).status()).toBe(401);
  expect(errors).toEqual([]);
  await userContext.close();
});

test('登录失败、空态页面与移动端可操作',async({page})=>{
  await page.goto('/');
  await page.locator('[name=email]').fill(process.env.APP_TEST_ADMIN_EMAIL);
  await page.locator('[name=password]').fill('incorrect-password');
  await page.getByRole('button',{name:'登录',exact:true}).click();
  await expect(page.locator('#login-error')).not.toBeEmpty();
  await page.locator('[name=password]').fill(process.env.APP_TEST_ADMIN_PASSWORD);
  await page.getByRole('button',{name:'登录',exact:true}).click();
  await expect(page.locator('form[data-form=loginDo]')).toHaveCount(0);
  await page.setViewportSize({width:390,height:844});
  // Mobile uses off-canvas left drawer (closed by default, not stacked at top) with zero horizontal overflow
  await expect(page.locator('[data-act=toggleNav]')).toBeVisible();
  await expect(page.locator('#main-side')).not.toHaveClass(/\bopen\b/);
  expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1)).toBe(true);
  await page.locator('[data-act=toggleNav]').click();
  await expect(page.locator('#main-side')).toHaveClass(/\bopen\b/);
  await page.locator('#main-side a[href="#/admin/tasks"]').first().click();
  await expect(page.locator('#main-side')).not.toHaveClass(/\bopen\b/);
  await expect(page.getByRole('heading',{name:'定时任务',exact:true}).first()).toBeVisible();
  expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1)).toBe(true);
  await page.getByRole('button',{name:'新建任务',exact:true}).click();
  await page.locator('form[data-form=jobDo] [name=name]').selectOption('daily_stats');
  await page.locator('form[data-form=jobDo] [name=every_seconds]').fill('600');
  await submitOverlay(page);
  expect((await getApi(page,'/api/jobs')).items.some(j=>j.config.kind==='daily_stats'&&j.every_seconds===600)).toBeTruthy();
  // Also verify Logs page segmented filter bar does not cause page horizontal overflow at 390px
  await navigate(page,'admin/logs','调用日志');
  expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1)).toBe(true);
});

test('运营表单保存、错误试运行、公告与真实 CSV 下载',async({page})=>{
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  await navigate(page,'admin/settings','设置');
  await page.locator('[data-setting="site.default_rpm"]').fill('75');
  await page.locator('[data-act=saveSettings]').click();
  await expect.poll(async()=>(await getApi(page,'/api/settings')).site.default_rpm).toBe(75);
  await page.reload();
  await expect(page.locator('[data-setting="site.default_rpm"]')).toHaveValue('75');

  await navigate(page,'admin/errors','错误提示');
  await page.locator('[data-act=openOv][data-t=err][data-id=new]').click();
  await page.locator('[data-form=errDo] [name=name]').fill('浏览器限流提示');
  await page.locator('[data-form=errDo] [name=match]').fill('429');
  await page.locator('[data-form=errDo] [name=reply]').fill('请求较多，请稍后重试。');
  await submitOverlay(page);
  await page.locator('#err-code').fill('429');
  await page.locator('#err-sample').fill('quota exhausted; Bearer local-fixture-sensitive');
  await page.locator('[data-act=errTest]').click();
  await expect(page.locator('.err-out')).toContainText('请求较多，请稍后重试。');
  await expect(page.locator('.err-out')).not.toContainText('local-fixture-sensitive');

  await navigate(page,'admin/ann','公告');
  await page.locator('[data-act=openOv][data-t=ann]:not([data-id])').click();
  await page.locator('[data-form=annDo] [name=title]').fill('验收公告');
  await page.locator('[data-form=annDo] [name=body]').fill('公告应持久化并按受众显示。');
  await submitOverlay(page);
  await expect(page.getByText('验收公告',{exact:true}).first()).toBeVisible();
  await navigate(page,'admin/logs','调用日志');
  const downloadPromise=page.waitForEvent('download');
  await page.getByRole('button',{name:/导出/}).click();
  const download=await downloadPromise;
  expect(download.suggestedFilename().endsWith('.csv')).toBeTruthy();
  const stream=await download.createReadStream();let csv='';for await(const chunk of stream)csv+=chunk.toString();
  expect(csv.startsWith('\uFEFFid,created_at,model,status')).toBeTruthy();
  expect(csv.includes('key_hash')).toBeFalsy();
  await page.screenshot({path:'artifacts/verified-admin-logs.png',fullPage:true});
  expect(errors).toEqual([]);
});

test('上传背景持久化、用户继承与页面覆盖、恢复默认',async({page,browser})=>{
  const path=require('node:path');
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  await navigate(page,'admin/look','外观');
  await page.locator('[data-bgfile]').setInputFiles(path.resolve(__dirname,'../fixtures/background.png'));
  await expect.poll(async()=> (await getApi(page,'/api/assets')).items.length).toBeGreaterThan(0);
  const asset=(await getApi(page,'/api/assets')).items.find(a=>a.name==='background.png');
  expect(asset.shared).toBeTruthy();
  await expect.poll(async()=>(await getApi(page,'/api/settings')).appearance?.global).toBe(asset.id);
  await page.reload();
  await expect(page.locator('#bg')).toHaveCSS('background-image',new RegExp(asset.id));
  const me=await getApi(page,'/api/auth/me'),password=randomBytes(18).toString('base64url');
  const response=await page.request.post('/api/users',{headers:{'X-CSRF-Token':me.csrf_token},data:{email:'appearance@example.test',name:'外观用户',password}});
  expect(response.status()).toBe(200);
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL});
  const user=await context.newPage();
  await login(user,'appearance@example.test',password);
  await navigate(user,'user/look','外观');
  await expect(user.locator('#bg')).toHaveCSS('background-image',new RegExp(asset.id));
  await user.locator('[data-act=bgPick][data-v=none]').click();
  await expect.poll(async()=>(await getApi(user,'/api/preferences')).item.background?.global).toBe('none');
  await expect(user.locator('#bg')).toHaveCSS('background-image','none');
  await user.locator('[data-bgpage="user/look"]').selectOption(asset.id);
  await expect(user.locator('#bg')).toHaveCSS('background-image',new RegExp(asset.id));
  await user.reload();
  await expect(user.locator('#bg')).toHaveCSS('background-image',new RegExp(asset.id));
  await user.locator('[data-act=bgReset]').click();
  await expect.poll(async()=>(await getApi(user,'/api/preferences')).item.background?.global).toBe(null);
  await expect(user.locator('#bg')).toHaveCSS('background-image',new RegExp(asset.id));
  await expect(page.locator('#bg')).toHaveCSS('background-image',new RegExp(asset.id));
  await user.screenshot({path:'artifacts/verified-user-appearance.png',fullPage:true});
  await context.close();
});
