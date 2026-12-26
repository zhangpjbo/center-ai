const {test,expect}=require('@playwright/test');
const {randomBytes,randomUUID}=require('node:crypto');

async function login(page,email,password){
  await page.goto('/');
  await page.locator('form[data-form=loginDo] [name=email]').fill(email);
  await page.locator('form[data-form=loginDo] [name=password]').fill(password);
  await page.locator('form[data-form=loginDo] button[type=submit]').click();
  await expect(page.locator('form[data-form=loginDo]')).toHaveCount(0);
}

async function get(page,path){
  const response=await page.request.get(path);
  expect(response.status()).toBe(200);
  return response.json();
}

async function admin(page){
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const identity=await get(page,'/api/auth/me');
  return async(method,path,data)=>{
    const response=await page.request.fetch(path,{method,headers:{'X-CSRF-Token':identity.csrf_token},data});
    expect(response.status()).toBe(200);
    return response.json();
  };
}

async function navigate(page,path,title){
  await page.locator(`a[href="#/${path}"]`).first().click();
  await expect(page.getByRole('heading',{name:title,exact:true}).first()).toBeVisible();
}

function channelData(name,publicModel='browser-list',upstreamModel='fixture-chat'){
  return {name,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['fixture-browser-upstream-key'],
    config:{available_models:[upstreamModel],guard:false,limit_guard:false}};
}

test('全员充值核对全站人数、取消不入账，响应丢失后重试只到账一次',async({page})=>{
  const write=await admin(page),password=randomBytes(18).toString('base64url');
  const create=async(name,enabled=true)=>(await write('POST','/api/users',{name,email:`${name}@example.test`,password,enabled})).item;
  const member=await create('bulk-visible'),disabled=await create('bulk-disabled',false);
  const adminUser=(await get(page,'/api/auth/me')).user,initialCount=(await get(page,'/api/users')).total;
  const wallet=user=>get(page,`/api/wallet?user_id=${user.id}`);
  const note='活动赠金 <验收>',requests=[];
  page.on('request',request=>{if(new URL(request.url()).pathname==='/api/wallet/topup-all')requests.push(request.postDataJSON());});
  await page.reload();
  await navigate(page,'admin/users','用户');
  await page.locator('[data-q=userQuery]').fill(member.email);
  await expect(page.locator('#tbl tbody tr')).toHaveCount(1);
  const open=page.getByRole('button',{name:'全员充值',exact:true}),dialog=page.getByRole('dialog');
  const review=dialog.getByRole('button',{name:'核对充值',exact:true});
  const fill=async()=>{
    await dialog.getByLabel('每人充值金额（美元）').fill('1.000001');
    await dialog.getByLabel('备注').fill(note);
    await review.click();
  };
  await open.click();
  await page.screenshot({path:'artifacts/bulk-topup-form.png',animations:'disabled'});
  await fill();
  await expect(dialog).toContainText(`${initialCount} 人`);
  await expect(dialog).toContainText(`$${(initialCount*1.000001).toFixed(6)}`);
  await expect(dialog).toContainText(note);
  await dialog.getByRole('button',{name:'返回修改'}).click();
  await expect(dialog.getByLabel('备注')).toHaveValue(note);
  await dialog.getByRole('button',{name:'取消'}).click();
  expect(requests).toHaveLength(0);

  await page.setViewportSize({width:390,height:844});
  await open.click();
  await fill();
  const joined=await create('bulk-joined');
  await dialog.getByRole('button',{name:'确认充值'}).click();
  await expect(page.locator('#toasts')).toContainText('用户总数已变化');
  await expect(dialog.getByLabel('每人充值金额（美元）')).toHaveValue('1.000001');
  expect((await wallet(member)).wallet.balance_micros).toBe(member.balance_micros);
  await review.click();
  await expect(dialog).toContainText(`${initialCount+1} 人`);
  await expect(dialog).toContainText(`$${((initialCount+1)*1.000001).toFixed(6)}`);
  const bounds=await dialog.boundingBox();
  expect(bounds.x).toBeGreaterThanOrEqual(0);
  expect(bounds.x+bounds.width).toBeLessThanOrEqual(390);
  await page.screenshot({path:'artifacts/bulk-topup-mobile.png',animations:'disabled'});
  await page.setViewportSize({width:1440,height:1000});
  await page.screenshot({path:'artifacts/bulk-topup-desktop.png',animations:'disabled'});

  await page.route('**/api/wallet/topup-all',async route=>{
    const committed=await route.fetch();
    expect(committed.status()).toBe(200);
    await route.abort('failed');
  },{times:1});
  await dialog.getByRole('button',{name:'确认充值'}).click();
  await expect(dialog.getByRole('button',{name:'重试原批次'})).toBeVisible();
  await page.reload();
  await open.click();
  await expect(dialog).toContainText('上次提交的结果尚未确认');
  await dialog.getByRole('button',{name:'重试原批次'}).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('#toasts')).toContainText(`已为 ${initialCount+1} 个账号充值`);
  await expect(page.locator('#tbl tbody tr').filter({hasText:member.email}).locator('td').nth(1)).toHaveText(`$${(member.balance_micros/1000000+1.000001).toFixed(2)}`);
  expect(requests).toHaveLength(3);
  expect(requests[2]).toEqual(requests[1]);
  for(const user of [adminUser,member,disabled,joined]){
    const account=await wallet(user);
    expect(account.wallet.balance_micros).toBe(user.balance_micros+1000001);
    expect(account.items.filter(entry=>entry.note===note)).toHaveLength(1);
  }
});

async function model(write,name,channel,upstream='fixture-chat',paid=false){
  await write('POST','/api/models',{name,prices:{input:paid?1000000:0,output:paid?2000000:0,cache_read:0,cache_write:0},capabilities:['stream'],config:{max_output_tokens:64,context_window:4096,concurrency:20},routes:[[{channel_id:channel,upstream_model:upstream,weight:100}]]});
}

test('真实渠道列表分页和搜索、调用日志日期筛选',async({page})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  const write=await admin(page),created=[];
  for(let i=0;i<22;i++){
    const channel=await write('POST','/api/channels',channelData(`分页验收-${String(i).padStart(2,'0')}`));
    created.push(channel.item.id);
  }
  await model(write,'browser-list',created[0]);
  const key=await write('POST','/api/keys',{name:'列表验收 Key'});
  const response=await page.request.post('/v1/chat/completions',{headers:{Authorization:`Bearer ${key.token}`},data:{model:'browser-list',messages:[{role:'user',content:'日期筛选验收'}],max_tokens:32}});
  expect(response.status()).toBe(200);
  await response.json();
  await page.reload();
  await navigate(page,'admin/channels','渠道');
  await page.locator('[data-q=chQuery]').fill('分页验收-');
  await expect(page.locator('#tbl tbody tr')).toHaveCount(20);
  await expect(page.locator('#tbl .pager')).toContainText('共 22 条');
  const firstPage=await page.locator('#tbl tbody tr').evaluateAll(rows=>rows.map(row=>row.dataset.id));
  await page.locator('[data-act=pgGo][data-k=channels][data-p="2"]').first().click();
  await expect(page.locator('#tbl tbody tr')).toHaveCount(2);
  const secondPage=await page.locator('#tbl tbody tr').evaluateAll(rows=>rows.map(row=>row.dataset.id));
  expect(new Set([...firstPage,...secondPage]).size).toBe(22);
  expect(new Set([...firstPage,...secondPage])).toEqual(new Set(created));
  await page.locator('[data-q=chQuery]').fill('分页验收-07');
  await expect(page.locator('#tbl tbody tr')).toHaveCount(1);
  await expect(page.locator('#tbl tbody tr')).toContainText('分页验收-07');
  await expect(page.locator('#tbl .pager')).toContainText('第 1–1 条，共 1 条');
  await page.locator('[data-q=chQuery]').fill('分页验收-');
  await page.locator('[data-pgsize=channels]').selectOption('10');
  await expect(page.locator('#tbl tbody tr')).toHaveCount(10);

  await navigate(page,'admin/logs','调用日志');
  await page.locator('[data-q=logQuery]').fill('browser-list');
  await expect(page.locator('#tbl tbody tr')).toHaveCount(1);
  await page.locator('[data-act=drOpen][data-k=logs]').click();
  await page.locator('[data-dr=from][data-k=logs]').fill('2099-01-01');
  await page.locator('[data-dr=to][data-k=logs]').fill('2099-01-02');
  const reload=page.waitForResponse(r=>r.url().includes('/api/logs?')&&r.request().method()==='GET'&&r.status()===200);
  await page.locator('[data-act=drPick][data-k=logs][data-v=custom]').click();
  await reload;
  await expect(page.locator('#tbl .empty')).toContainText('没有符合条件的记录');
  await page.locator('[data-act=drOpen][data-k=logs]').click();
  await page.locator('[data-act=drPick][data-k=logs][data-v=today]').click();
  await expect(page.locator('#tbl tbody tr')).toHaveCount(1);
  const logs=await get(page,'/api/logs?model=browser-list');
  expect(logs.items[0].status).toBe('succeeded');
  expect(errors).toEqual([]);
});

test('渠道批量启停持久化、键盘打开与关闭抽屉',async({page},testInfo)=>{
  const updates=[],started=Date.now(),record=(kind,request,status)=>{if(request.method()==='PATCH'&&new URL(request.url()).pathname.startsWith('/api/channels/'))updates.push({kind,elapsed:Date.now()-started,path:new URL(request.url()).pathname,status});};
  page.on('request',request=>record('start',request));page.on('response',response=>record('response',response.request(),response.status()));page.on('requestfailed',request=>record('failed',request,request.failure()?.errorText));
  try{
  const write=await admin(page),ids=[];
  for(const name of ['批量验收甲','批量验收乙']){
    const result=await write('POST','/api/channels',channelData(name,'browser-batch'));
    ids.push(result.item.id);
  }
  await page.reload();
  await navigate(page,'admin/channels','渠道');
  await page.locator('[data-q=chQuery]').fill('批量验收');
  await expect(page.locator('#tbl tbody tr')).toHaveCount(2);
  await page.locator('[data-act=chSelAll]').check();
  await expect(page.locator('#batchbar')).toContainText('已选 2 个渠道');
  await page.locator('#batchbar [data-act=chBatch][data-v=off]').click();
  await expect.poll(async()=>{
    const items=(await get(page,'/api/channels?limit=100')).items.filter(item=>ids.includes(item.id));
    return items.length===2&&items.every(item=>item.enabled===false);
  }).toBe(true);
  await page.reload();
  await page.locator('[data-q=chQuery]').fill('批量验收');
  await expect(page.locator('#tbl tbody tr.dim')).toHaveCount(2);
  await page.locator('[data-act=chSelAll]').check();
  await page.locator('#batchbar [data-act=chBatch][data-v=on]').click();
  await expect.poll(async()=>{
    const items=(await get(page,'/api/channels?limit=100')).items.filter(item=>ids.includes(item.id));
    return items.length===2&&items.every(item=>item.enabled===true);
  }).toBe(true);
  await expect(page.locator('#tbl tbody tr.dim')).toHaveCount(0);
  await page.locator('#tbl tbody tr').first().focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('[data-bind=name]')).toHaveValue(/批量验收/);
  await page.keyboard.press('Escape');
  await expect(page.locator('[data-bind=name]')).toHaveCount(0);
  }catch(error){
    // Only paths, statuses and timing: never capture credentials or request bodies.
    await testInfo.attach('channel-update-timing',{body:JSON.stringify(updates,null,2),contentType:'application/json'});
    throw error;
  }
});

test('浏览器停止真实流式请求后释放冻结并只结算一次',async({page,browser})=>{
  const write=await admin(page),password=randomBytes(18).toString('base64url');
  const account=await write('POST','/api/users',{name:'取消验收用户',email:'cancel-browser@example.test',password});
  await write('POST','/api/wallet/adjust',{user_id:account.item.id,operation_id:randomUUID(),amount_micros:1000000,note:'取消流程验收'});
  const channel=await write('POST','/api/channels',channelData('取消验收渠道','browser-cancel','fixture-slow'));
  await model(write,'browser-cancel',channel.item.id,'fixture-slow',true);
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN'});
  const user=await context.newPage(),errors=[];
  user.on('pageerror',error=>errors.push(error.message));
  await login(user,'cancel-browser@example.test',password);
  await navigate(user,'user/play','调试台');
  await user.locator('[data-sel=playModel]').selectOption('browser-cancel');
  await user.locator('[data-keep=playPrompt]').fill('收到首段后停止本次请求');
  await user.locator('[data-act=playRun]').click();
  await expect(user.getByTestId('play-output')).toContainText('可取消流开始');
  await expect.poll(async()=>(await get(user,'/api/wallet')).wallet.reserved_micros).toBeGreaterThan(0);
  await user.locator('[data-act=playStop]').click();
  await expect(user.locator('[data-act=playStop]')).toHaveCount(0);
  await expect.poll(async()=>(await get(user,'/api/wallet')).wallet.reserved_micros).toBe(0);
  await expect.poll(async()=>{
    const logs=await get(user,'/api/logs?model=browser-cancel');
    return logs.items[0]?.status;
  }).toBe('uncertain');
  const logs=await get(user,'/api/logs?model=browser-cancel'),wallet=await get(user,'/api/wallet');
  expect(logs.total).toBe(1);
  expect(logs.items[0].usage.requires_review).toBe(true);
  const charges=wallet.items.filter(item=>item.kind==='usage');
  expect(charges).toHaveLength(1);
  expect(charges[0].request_id).toBe(logs.items[0].id);
  expect(-charges[0].amount_micros).toBe(logs.items[0].billed_micros);
  expect(logs.items[0].billed_micros).toBeGreaterThan(0);
  expect(wallet.wallet.balance_micros).toBe(1000000-logs.items[0].billed_micros);
  await expect(user.locator('#play-out')).toContainText('待核查');
  expect((await get(user,'/api/stats')).summary.active).toBe(0);
  expect(errors).toEqual([]);
  await context.close();
});
