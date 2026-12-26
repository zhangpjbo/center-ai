const {test,expect}=require('@playwright/test');
const {randomUUID,randomBytes}=require('node:crypto');

async function login(page,email,password){
  await page.goto('/');
  await page.locator('[name=email]').fill(email);
  await page.locator('[name=password]').fill(password);
  await page.locator('form[data-form=loginDo] button[type=submit]').click();
  await expect(page.locator('form[data-form=loginDo]')).toHaveCount(0);
}
async function api(page,method,path,data){
  const identity=await (await page.request.get('/api/auth/me')).json();
  const response=await page.request.fetch(path,{method,headers:{'X-CSRF-Token':identity.csrf_token},data});
  expect(response.status(),`${method} ${path}`).toBe(200);
  return response.json();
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
async function models(page,role,name){
  await openMobileNav(page);
  await page.locator(`a[href="#/${role}/models"]`).first().click();
  await page.locator(`[data-act="${role==='admin'?'pickModel':'pickUmodel'}"][data-id="${name}"]`).click();
  return page.locator(`[data-model-health="${name}"]`);
}
function total(section){return section.locator('.mh-summary > div').filter({hasText:'实际请求总数'}).locator('b');}

test('模型健康状态在日志刷新和切换页面后保留，并读取新增请求',async({page,browser})=>{
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),name=`health-${suffix}`,empty=`health-empty-${suffix}`;
  const channel=(await api(page,'POST','/api/channels',{name,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['local-health-fixture']})).item;
  const key=await api(page,'POST','/api/keys',{name});
  const request=async()=>{
    const response=await page.request.post('/v1/chat/completions',{headers:{Authorization:`Bearer ${key.token}`},data:{model:name,messages:[{role:'user',content:'health check'}],max_tokens:32}});
    expect(response.status()).toBe(200);await response.json();
  };
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN'});
  try{
    for(const model of [name,empty])await api(page,'POST','/api/models',{name:model,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:channel.id,weight:100,upstream_model:'fixture-chat'}]]});
    await request();
    await page.reload();
    const section=await models(page,'admin',name);
    await expect(total(section)).toHaveText('1');
    await expect(section.getByRole('img')).toHaveAttribute('aria-label',/共 1 次请求，成功 1 次/);
    await page.locator('a[href="#/admin/logs"]').first().click();
    await page.getByRole('button',{name:'刷新',exact:true}).click();
    await expect(page.locator('#toasts')).toContainText('调用日志已刷新');
    await models(page,'admin',name);
    await expect(total(section)).toHaveText('1');

    // A new call after page load must appear when returning from another page.
    await page.locator('a[href="#/admin/logs"]').first().click();
    await request();
    const logRefresh=page.waitForResponse(response=>new URL(response.url()).pathname==='/api/logs'&&response.ok());
    await page.getByRole('switch',{name:'自动刷新调用日志'}).click();
    await expect(page.getByRole('switch',{name:'自动刷新调用日志'})).toHaveAttribute('aria-checked','true');
    await logRefresh;
    await expect(page.locator('#tbl tbody tr').filter({hasText:name})).toHaveCount(2);
    await models(page,'admin',name);
    await expect(total(section)).toHaveText('2');
    await section.getByRole('button',{name:'表格',exact:true}).click();
    await expect(section.locator('tbody tr').filter({has:page.locator('td.num').filter({hasText:/^2$/})})).toHaveCount(1);
    await section.getByRole('button',{name:'图表',exact:true}).click();
    await section.screenshot({path:'artifacts/model-health-admin.png',animations:'disabled',timeout:10000});
    await models(page,'admin',empty);
    await expect(total(page.locator(`[data-model-health="${empty}"]`))).toHaveText('0');
    await models(page,'admin',name);
    await expect(total(section)).toHaveText('2');

    const email=`health-reader-${suffix}@example.test`,password=randomBytes(20).toString('hex');
    await api(page,'POST','/api/users',{name:'健康图验收用户',email,password});
    const userPage=await context.newPage();userPage.on('pageerror',e=>errors.push(e.message));
    await userPage.setViewportSize({width:390,height:844});
    await login(userPage,email,password);
    const userSection=await models(userPage,'user',name);
    await expect(total(userSection)).toHaveText('2');
    await openMobileNav(userPage);
    await userPage.locator('a[href="#/user/logs"]').first().click();
    await userPage.getByRole('button',{name:'刷新',exact:true}).click();
    await expect(userPage.locator('#toasts')).toContainText('调用日志已刷新');
    await models(userPage,'user',name);
    await expect(total(userSection)).toHaveText('2');
    await userSection.scrollIntoViewIfNeeded();
    await userPage.screenshot({path:'artifacts/model-health-user-mobile.png',animations:'disabled',timeout:10000});
    expect((await api(userPage,'GET','/api/logs')).total).toBe(0);
    expect(errors).toEqual([]);
  }finally{
    await context.close();
    await api(page,'DELETE',`/api/channels/${channel.id}`);
  }
});
