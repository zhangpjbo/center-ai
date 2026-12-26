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
  const result=await page.request.fetch(path,{method,headers:{'X-CSRF-Token':identity.csrf_token},data});
  expect(result.status(),`${method} ${path}`).toBe(200);
  return result.json();
}

test('调用日志展示任意客户端、代理来源 IP 与联网城市，用户和管理员均可查看',async({page,browser})=>{
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const initial=(await api(page,'GET','/api/settings')).site;
  const suffix=randomUUID().slice(0,8),name=`geo-log-${suffix}`,email=`${name}@example.test`,password=randomBytes(20).toString('hex');
  const channel=(await api(page,'POST','/api/channels',{name,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['local-geo-fixture']})).item;
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN'});
  try{
    await api(page,'POST','/api/settings/site',{...initial,log_ip:true,log_client:true,geo:true});
    const user=(await api(page,'POST','/api/users',{name,email,password})).item;
    await api(page,'POST','/api/models',{name,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:channel.id,weight:100,upstream_model:'fixture-chat'}]]});
    const key=await api(page,'POST','/api/keys',{name,user_id:user.id});
    const relay=await page.request.post('/v1/chat/completions',{headers:{Authorization:`Bearer ${key.token}`,'User-Agent':'My Custom Client/3.0 (Linux)','CF-Connecting-IP':'8.8.4.4'},data:{model:name,messages:[{role:'user',content:'client log check'}],max_tokens:32}});
    expect(relay.status()).toBe(200);
    await relay.json();
    const id=relay.headers()['x-request-id'];
    await expect.poll(async()=>(await api(page,'GET',`/api/logs/${id}`)).item.metadata.region).toBe('中国 广东省 深圳市');
    const metadata=(await api(page,'GET',`/api/logs/${id}`)).item.metadata;
    expect(metadata).toMatchObject({client:'My Custom Client/3.0',user_agent:'My Custom Client/3.0 (Linux)',ip:'8.8.4.4'});
    await page.reload();
    await page.locator('a[href="#/admin/logs"]').first().click();
    const adminRow=page.locator(`#tbl tr[data-id="${id}"]`);
    await expect(adminRow).toContainText('My Custom Client/3.0');
    await expect(adminRow).toContainText('中国 广东省 深圳市');
    await expect(adminRow.locator('.log-client')).toHaveAttribute('title','My Custom Client/3.0 (Linux)');
    await page.screenshot({path:'artifacts/log-client-geo-desktop.png'});
    await adminRow.click();
    await expect(page.locator('#overlay')).toContainText('My Custom Client/3.0 (Linux)');
    await expect(page.locator('#overlay')).toContainText('中国 广东省 深圳市（大致位置）');

    const userPage=await context.newPage();userPage.on('pageerror',e=>errors.push(e.message));
    await userPage.setViewportSize({width:390,height:844});
    await login(userPage,email,password);
    await userPage.locator('[data-act=toggleNav]').click();
    await expect(userPage.locator('#main-side')).toHaveClass(/\bopen\b/);
    await userPage.locator('a[href="#/user/logs"]').first().click();
    const row=userPage.locator(`#tbl tr[data-id="${id}"]`);
    await expect(row).toContainText('My Custom Client/3.0');
    await expect(row).toContainText('8.8.4.4');
    await expect(row).toContainText('中国 广东省 深圳市');
    await row.click();
    await expect(userPage.locator('#overlay')).toContainText('My Custom Client/3.0 (Linux)');
    await expect(userPage.locator('#overlay')).toContainText('中国 广东省 深圳市');
    await userPage.screenshot({path:'artifacts/log-client-geo-mobile.png',animations:'disabled',timeout:10000});
    const own=(await api(userPage,'GET',`/api/logs?query=${encodeURIComponent('My Custom Client/3.0')}`));
    expect(own.total).toBe(1);
    expect(own.items[0].cost_micros).toBeUndefined();
    expect(errors).toEqual([]);
  }finally{
    await context.close();
    await api(page,'POST','/api/settings/site',initial);
    await api(page,'DELETE',`/api/channels/${channel.id}`);
  }
});
