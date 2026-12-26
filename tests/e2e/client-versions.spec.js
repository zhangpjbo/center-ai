const {test,expect}=require('@playwright/test');
const {randomUUID}=require('node:crypto');
async function api(page,method,path,data){
  const me=await (await page.request.get('/api/auth/me')).json();
  const response=await page.request.fetch(path,{method,headers:{'X-CSRF-Token':me.csrf_token},data});
  expect(response.status(),path).toBe(200);return response.json();
}
test('渠道和调试台可获取最新客户端版本、自定义版本和完整 UA',async({page})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await page.goto('/');
  await page.locator('[name=email]').fill(process.env.APP_TEST_ADMIN_EMAIL);
  await page.locator('[name=password]').fill(process.env.APP_TEST_ADMIN_PASSWORD);
  await page.locator('form[data-form=loginDo] button[type=submit]').click();
  await expect(page.locator('form[data-form=loginDo]')).toHaveCount(0);
  const name='client-'+randomUUID().slice(0,8);
  const channel=(await api(page,'POST','/api/channels',{name,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['local-version-fixture']})).item;
  await api(page,'POST','/api/models',{name,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['stream'],config:{upstream_client:'codex@1.2.3'},routes:[[{channel_id:channel.id,weight:100,upstream_model:'fixture-chat'}]]});
  const lastUA=async()=> (await (await page.request.get(process.env.MOCK_UPSTREAM_URL+'/last-user-agent')).json()).user_agent;
  try{
    await page.reload();
    await page.locator('a[href="#/admin/channels"]').first().click();
    await page.locator(`[data-act="openOv"][data-t="channel"][data-id="${channel.id}"]`).click();
    await page.getByRole('tab',{name:/高级设置/}).click();
    let picker=page.locator('[data-client-picker="channel"]');
    await picker.locator('[data-client-kind]').selectOption('claude-code');
    await picker.getByRole('button',{name:'获取并使用最新版'}).click();
    await expect(picker.locator('[data-client-version]')).toHaveValue('9.8.7');
    await expect(picker.locator('[data-client-preview]')).toContainText('claude-cli/9.8.7');
    await page.locator('[data-act="saveCh"]').click();
    await expect(page.locator('[data-client-picker="channel"]')).toHaveCount(0);
    expect((await api(page,'GET',`/api/channels/${channel.id}`)).item.config.upstream_client).toBe('claude-code@9.8.7');
    await api(page,'POST',`/api/channels/${channel.id}/models`,{});
    expect(await lastUA()).toBe('claude-cli/9.8.7 (external, cli)');

    await page.locator(`[data-act="openOv"][data-t="channel"][data-id="${channel.id}"]`).click();
    await page.getByRole('tab',{name:/高级设置/}).click();
    picker=page.locator('[data-client-picker="channel"]');
    await expect(picker.locator('[data-client-version]')).toHaveValue('9.8.7');
    await picker.locator('[data-client-version]').fill('7.6.5');
    await page.locator('[data-act="saveCh"]').click();
    await expect(picker).toHaveCount(0);
    await api(page,'POST',`/api/channels/${channel.id}/test`,{});
    expect(await lastUA()).toBe('claude-cli/7.6.5 (external, cli)');

    await page.locator(`[data-act="openOv"][data-t="channel"][data-id="${channel.id}"]`).click();
    await page.getByRole('tab',{name:/高级设置/}).click();
    await picker.locator('[data-client-kind]').selectOption('custom');
    await picker.locator('[data-client-ua]').fill('Team Client/4.2 (Linux)');
    await page.locator('[data-act="saveCh"]').click();
    await expect(picker).toHaveCount(0);
    await api(page,'POST',`/api/channels/${channel.id}/models`,{});
    expect(await lastUA()).toBe('Team Client/4.2 (Linux)');

    await page.locator('a[href="#/admin/play"]').first().click();
    await page.locator('[data-sel="playModel"]').selectOption(name);
    await page.locator('[data-sel="playCh"]').selectOption(channel.id);
    picker=page.locator('[data-client-picker="play"]');
    await picker.locator('[data-client-kind]').selectOption('codex');
    await picker.getByRole('button',{name:'获取并使用最新版'}).click();
    await expect(picker.locator('[data-client-version]')).toHaveValue('9.8.7');
    await page.locator('[data-keep="playPrompt"]').fill('local client header check');
    const send=async()=>{
      const done=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/play');
      await page.locator('[data-act="playRun"]').click();
      expect((await done).status()).toBe(200);
      await expect(page.locator('[data-act="playRun"]')).toBeEnabled();
      await expect(page.locator('[data-testid="play-output"]')).toContainText('验证成功');
    };
    await send();expect(await lastUA()).toBe('codex-cli/9.8.7');
    await picker.locator('[data-client-version]').fill('8.7.6');
    await send();expect(await lastUA()).toBe('codex-cli/8.7.6');
    await page.route('**/api/upstream-clients/codex/latest',route=>route.fulfill({status:502,contentType:'application/json',body:JSON.stringify({error:{message:'模拟发布源暂不可用'}})}));
    await picker.getByRole('button',{name:'获取并使用最新版'}).click();
    await expect(picker.locator('[data-client-status]')).toContainText('当前版本未更改');
    await expect(picker.locator('[data-client-version]')).toHaveValue('8.7.6');
    await page.unroute('**/api/upstream-clients/codex/latest');
    await page.setViewportSize({width:390,height:844});
    await picker.locator('[data-client-kind]').selectOption('custom');
    await picker.locator('[data-client-ua]').fill('Debug Client/5.0 (Mobile)');
    await send();expect(await lastUA()).toBe('Debug Client/5.0 (Mobile)');
    await picker.scrollIntoViewIfNeeded();
    await page.screenshot({path:'artifacts/client-versions-mobile.png'});
    await picker.locator('[data-client-kind]').selectOption('');
    await send();expect(await lastUA()).toBe('codex-cli/1.2.3');
    await page.setViewportSize({width:1440,height:1000});
    await page.locator('a[href="#/admin/models"]').first().click();
    await page.locator(`[data-act="pickModel"][data-id="${name}"]`).click();
    await page.locator(`[data-act="openOv"][data-t="model"][data-id="${name}"]`).click();
    picker=page.locator('[data-client-picker="model"]');
    await expect(picker.locator('[data-client-version]')).toHaveValue('1.2.3');
    await picker.locator('[data-client-kind]').selectOption('custom');
    await picker.locator('[data-client-ua]').fill('Model Client/6.0');
    await page.locator('[name=free_ok]').check();
    await page.locator('button[form="ovf"]').click();
    await expect(picker).toHaveCount(0);
    expect((await api(page,'GET',`/api/models/${name}`)).item.config.upstream_client).toBe('custom:Model Client/6.0');
    expect(errors).toEqual([]);
  }finally{
    await api(page,'DELETE',`/api/channels/${channel.id}`);
  }
});
