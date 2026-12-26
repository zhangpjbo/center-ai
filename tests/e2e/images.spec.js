const {test,expect}=require('@playwright/test');
const {randomUUID,randomBytes}=require('node:crypto');
const fs=require('node:fs/promises');
async function login(page,email,password){
  await page.goto('/');await page.locator('[name=email]').fill(email);await page.locator('[name=password]').fill(password);
  await page.locator('form[data-form=loginDo] button[type=submit]').click();await expect(page.locator('form[data-form=loginDo]')).toHaveCount(0);
}
async function openNav(page){
  const toggle=page.locator('[data-act=toggleNav]');
  if(await toggle.isVisible()){
    const side=page.locator('#main-side');
    if(!await side.evaluate(el=>el.classList.contains('open'))){
      await toggle.click();
      await expect(side).toHaveClass(/\bopen\b/);
    }
  }
}
async function navTo(page,href){await openNav(page);await page.locator(`a[href="${href}"]`).first().click();}
async function logoutNav(page){await openNav(page);await page.locator('[data-act=logout]').click();}
async function api(page,method,path,data){
  const identity=await (await page.request.get('/api/auth/me')).json();
  const response=await page.request.fetch(path,{method,headers:{'X-CSRF-Token':identity.csrf_token},data});
  expect(response.status(),`${method} ${path}: ${await response.text()}`).toBe(200);return response.json();
}
test('OpenAI 和 Gemini 生图支持规格定价、预览下载和图片计费日志',async({page,browser})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),models=[],channels=[];
  const identity=(await api(page,'GET','/api/auth/me')).user;
  await api(page,'POST','/api/wallet/adjust',{user_id:identity.id,amount_micros:2000000,note:'本地生图验收',operation_id:randomUUID()});
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN',viewport:{width:390,height:844}});
  try{
    for(const provider of ['openai','gemini']){
      const name=`image-${provider}-${suffix}`;
      const channel=(await api(page,'POST','/api/channels',{name,protocol:provider,base_url:process.env.MOCK_UPSTREAM_URL,keys:['local-image-fixture'],config:{guard:false}})).item;channels.push(channel.id);
      await api(page,'POST','/api/models',{name,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{image_generation:{provider,max_images:provider==='openai'?2:1,variants:[{size:provider==='openai'?'64x64':'1K',quality:provider==='openai'?'medium':'',aspect_ratio:provider==='gemini'?'1:1':'',price_micros:100000}]}},routes:[[{channel_id:channel.id,weight:100,upstream_model:'fixture-image'}]]});models.push(name);
    }
    await page.reload();await page.locator('a[href="#/admin/models"]').first().click();
    await page.locator(`[data-act="pickModel"][data-id="${models[0]}"]`).click();
    await expect(page.getByText('图片价格（美元 / 张）')).toBeVisible();
    await page.locator(`[data-act="openOv"][data-t="model"][data-id="${models[0]}"]`).click();
    await expect(page.locator('[name=image_provider]')).toHaveValue('openai');
    await page.locator('[data-image-field=price]').fill('0.120001');
    await page.locator('[data-act=imagePriceAdd]').click();
    await page.locator('[data-image-variant]').nth(1).locator('[data-image-field=quality]').selectOption('high');
    await page.locator('[data-image-variant]').nth(1).locator('[data-image-field=price]').fill('0.2');
    await page.locator('button[form="ovf"]').click();await expect(page.locator('[name=image_provider]')).toHaveCount(0);
    const saved=(await api(page,'GET',`/api/models/${models[0]}`)).item;
    expect(saved.config.image_generation.variants.map(v=>v.price_micros)).toEqual([120001,200000]);
    await page.locator('a[href="#/admin/play"]').first().click();await page.locator('[data-sel=playMode]').selectOption('image');
    await page.locator('[data-sel=playModel]').selectOption(models[0]);
    await expect(page.locator('[data-sel=playStream]')).toHaveCount(0);
    await page.locator('[data-sel=playImageCount]').selectOption('2');await page.locator('[data-keep=playPrompt]').fill('一片绿色叶子');
    const wait=page.waitForResponse(response=>new URL(response.url()).pathname==='/api/play');
    await page.locator('[data-act=playRun]').click();expect((await wait).status()).toBe(200);
    await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('[data-testid=generated-image]')).toHaveCount(2);await expect(page.locator('.play-meta')).toContainText('$0.240002');
    await expect.poll(()=>page.locator('[data-testid=generated-image]').first().evaluate(img=>img.naturalWidth)).toBe(64);
    const [download]=await Promise.all([page.waitForEvent('download'),page.locator('[data-testid=download-image]').first().click()]);
    const bytes=await fs.readFile(await download.path());expect(bytes.subarray(0,8).toString('hex')).toBe('89504e470d0a1a0a');
    await page.screenshot({path:'artifacts/image-generation-desktop.png'});
    const log=(await api(page,'GET','/api/logs?model='+models[0])).items[0];expect(log.usage.images).toBe(2);expect(log.billed_micros).toBe(240002);
    await page.locator('a[href="#/admin/logs"]').first().click();await page.locator(`[data-t=log][data-id="${log.id}"]`).click();
    await expect(page.locator('[data-testid=image-billed]')).toHaveText('$0.240002');await expect(page.locator('#overlay')).toContainText('2 / 2 张');
    await page.getByRole('dialog').getByRole('button',{name:'关闭',exact:true}).click();

    const password=randomBytes(18).toString('hex'),email=`image-reader-${suffix}@example.test`;
    const user=(await api(page,'POST','/api/users',{name:'生图验收用户',email,password})).item;
    await api(page,'POST','/api/wallet/adjust',{user_id:user.id,amount_micros:1000000,note:'本地生图验收',operation_id:randomUUID()});
    const mobile=await context.newPage();mobile.on('pageerror',error=>errors.push(error.message));await login(mobile,email,password);
    await navTo(mobile,'#/user/models');await mobile.locator(`[data-act=pickUmodel][data-id="${models[1]}"]`).click();
    await expect(mobile.getByText('图片价格（美元 / 张）')).toBeVisible();
    await navTo(mobile,'#/user/play');await mobile.locator('[data-sel=playMode]').selectOption('image');await mobile.locator('[data-sel=playModel]').selectOption(models[1]);
    await expect(mobile.locator('[data-sel=playCh]')).toHaveCount(0);await mobile.locator('[data-keep=playPrompt]').fill('一片绿色叶子');
    await mobile.locator('[data-act=playRun]').click();await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(1);await expect(mobile.locator('.play-meta')).toContainText('$0.100000');await expect(mobile.locator('[data-act=playRun]')).toBeEnabled();await expect(mobile.locator('.play-meta')).toContainText('1 张');
    await mobile.locator('[data-testid=generated-image]').scrollIntoViewIfNeeded();await mobile.screenshot({path:'artifacts/image-generation-mobile.png'});
    const own=(await api(mobile,'GET','/api/logs')).items[0];expect(own.usage.images).toBe(1);expect(own.cost_micros).toBeUndefined();expect(own.price_snapshot.billing_mode).toBe('per_image');expect(own.price_snapshot.image.price_micros).toBe(100000);expect(own.price_snapshot.cost_rate_ppm).toBeUndefined();
    await mobile.locator('[data-act=playClear]').click();await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(0);
    expect(errors).toEqual([]);
  }finally{
    await context.close();for(const id of channels)await api(page,'DELETE',`/api/channels/${id}`);
  }
});


test('参考图编辑支持独立价格、遮罩、继续编辑及手机账户隔离',async({page,browser})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),channels=[],names=[];
  const owner=(await api(page,'GET','/api/auth/me')).user.id;
  await api(page,'POST','/api/wallet/adjust',{user_id:owner,amount_micros:2000000,note:'图片编辑验收',operation_id:randomUUID()});
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN',viewport:{width:390,height:844}});
  // Deterministic real PNG fixtures, including a transparent same-size mask.
  const {execFileSync}=require('node:child_process');
  const makePng=alpha=>execFileSync('python3',['-c',`import struct,zlib,sys
def chunk(k,v): return struct.pack('>I',len(v))+k+v+struct.pack('>I',zlib.crc32(k+v)&0xffffffff)
sys.stdout.buffer.write(b'\\x89PNG\\r\\n\\x1a\\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',64,64,8,${alpha?6:2},0,0,0))+chunk(b'IDAT',zlib.compress((b'\\0'+bytes([30,120,70${alpha?',0':''}])*64)*64))+chunk(b'IEND',b''))`]);
  const source=makePng(false),mask=makePng(true);
  expect(source.subarray(0,8).toString('hex')).toBe('89504e470d0a1a0a');
  try{
    for(const provider of ['openai','gemini']){
      const name=`edit-${provider}-${suffix}`;names.push(name);
      const channel=(await api(page,'POST','/api/channels',{name,protocol:provider,base_url:process.env.MOCK_UPSTREAM_URL,keys:['edit-local-fixture'],config:{guard:false}})).item;channels.push(channel.id);
      await api(page,'POST','/api/models',{name,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{image_generation:{provider,max_images:provider==='openai'?2:1,editing:{max_input_images:2,masks:provider==='openai'},variants:[{size:provider==='openai'?'64x64':'1K',quality:provider==='openai'?'medium':'',aspect_ratio:provider==='gemini'?'1:1':'',price_micros:100000,edit_price_micros:200000}]}},routes:[[{channel_id:channel.id,weight:100,upstream_model:'fixture-edit'}]]});
    }
    await page.reload();await page.locator('a[href="#/admin/models"]').first().click();await page.locator(`[data-act=pickModel][data-id="${names[0]}"]`).click();
    await page.locator(`[data-act=openOv][data-t=model][data-id="${names[0]}"]`).click();
    await expect(page.locator('[name=image_edit_enabled]')).toBeChecked();await page.locator('[data-image-field=edit_price]').fill('0.250001');
    await page.locator('button[form=ovf]').click();await expect(page.locator('[name=image_edit_enabled]')).toHaveCount(0);
    expect((await api(page,'GET',`/api/models/${names[0]}`)).item.config.image_generation.variants[0].edit_price_micros).toBe(250001);
    await page.locator('a[href="#/admin/play"]').first().click();await page.locator('[data-sel=playMode]').selectOption('image');await page.locator('[data-sel=playModel]').selectOption(names[0]);
    await page.locator('[data-sel=playImageOperation]').selectOption('edit');
    await page.locator('[data-image-upload=reference]').setInputFiles({name:'leaf.png',mimeType:'image/png',buffer:source});await expect(page.locator('.image-input-previews img')).toHaveCount(1);
    await page.locator('[data-image-upload=mask]').setInputFiles({name:'mask.png',mimeType:'image/png',buffer:mask});await expect(page.locator('.image-mask img')).toHaveCount(1);
    await page.locator('[data-keep=playPrompt]').fill('把叶子改成蓝色');
    await page.locator('[data-act=playRun]').click();await expect(page.locator('[data-testid=generated-image]')).toHaveCount(1);await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('.play-meta')).toContainText('$0.250001');
    const first=(await api(page,'GET','/api/logs?model='+names[0])).items[0];expect(first.price_snapshot.image.operation).toBe('edit');expect(first.price_snapshot.image.mask).toBe(true);expect(first.price_snapshot.image.input_images).toBe(1);
    await page.locator('[data-act=playEditResult]').click();await expect(page.locator('.image-input-previews img')).toHaveCount(1);await expect(page.locator('.image-mask')).toHaveCount(0);
    await page.locator('[data-keep=playPrompt]').fill('再增加一滴露水');await page.locator('[data-act=playRun]').click();await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('.play-meta')).toContainText('$0.250001');
    expect((await api(page,'GET','/api/logs?model='+names[0])).items).toHaveLength(2);
    await page.screenshot({path:'artifacts/image-editing-desktop.png'});
    const password=randomBytes(18).toString('hex'),email=`edit-reader-${suffix}@example.test`;
    const user=(await api(page,'POST','/api/users',{name:'图片编辑验收用户',email,password})).item;await api(page,'POST','/api/wallet/adjust',{user_id:user.id,amount_micros:1000000,note:'编辑验收',operation_id:randomUUID()});
    const mobile=await context.newPage();mobile.on('pageerror',error=>errors.push(error.message));await login(mobile,email,password);
    await navTo(mobile,'#/user/play');await mobile.locator('[data-sel=playMode]').selectOption('image');await mobile.locator('[data-sel=playModel]').selectOption(names[1]);await mobile.locator('[data-sel=playImageOperation]').selectOption('edit');
    await expect(mobile.locator('[data-image-upload=mask]')).toHaveCount(0);
    await mobile.locator('[data-image-upload=reference]').setInputFiles({name:'reference.png',mimeType:'image/png',buffer:source});await expect(mobile.locator('.image-input-previews img')).toHaveCount(1);
    await mobile.locator('[data-keep=playPrompt]').fill('把背景改成天空');await mobile.locator('[data-act=playRun]').click();await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(1);await expect(mobile.locator('[data-act=playRun]')).toBeEnabled();await expect(mobile.locator('.play-meta')).toContainText('$0.200000');
    const own=(await api(mobile,'GET','/api/logs')).items[0];expect(own.cost_micros).toBeUndefined();expect(own.price_snapshot.image.operation).toBe('edit');
    await mobile.locator('[data-testid=generated-image]').scrollIntoViewIfNeeded();await mobile.screenshot({path:'artifacts/image-editing-mobile.png'});
    await mobile.locator('[data-act=playClear]').click();await expect(mobile.locator('.image-input-previews img')).toHaveCount(0);await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(0);
    await logoutNav(mobile);await expect(mobile.locator('form[data-form=loginDo]')).toBeVisible();await login(mobile,email,password);await navTo(mobile,'#/user/play');await expect(mobile.locator('.image-input-previews img')).toHaveCount(0);
    expect(errors).toEqual([]);
  }finally{await context.close();for(const id of channels)await api(page,'DELETE',`/api/channels/${id}`);}
});


test('Responses 与 Gemini 图片对话支持连续修改、轮数限制和身份隔离',async({page,browser})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  const timings=[],active=new Map();
  const watch=p=>{
    p.on('request',r=>{const path=new URL(r.url()).pathname;if(path.startsWith('/api/'))active.set(r,{path,method:r.method(),start:Date.now()});});
    p.on('requestfinished',async r=>{const item=active.get(r);if(!item)return;const response=await r.response();timings.push({...item,status:response?.status(),elapsed:Date.now()-item.start});active.delete(r);});
    p.on('requestfailed',r=>{const item=active.get(r);if(item){timings.push({...item,error:r.failure()?.errorText,elapsed:Date.now()-item.start});active.delete(r);}});
  };watch(page);
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),channels=[],names=[];
  const owner=(await api(page,'GET','/api/auth/me')).user.id;
  await api(page,'POST','/api/wallet/adjust',{user_id:owner,amount_micros:3000000,note:'图片对话验收',operation_id:randomUUID()});
  const context=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN',viewport:{width:390,height:844}});
  try{
    for(const provider of ['openai','gemini']){
      const name=`conversation-${provider}-${suffix}`;names.push(name);
      const channel=(await api(page,'POST','/api/channels',{name,protocol:provider,base_url:process.env.MOCK_UPSTREAM_URL,keys:['conversation-local-fixture'],config:{guard:false}})).item;channels.push(channel.id);
      const image={provider,max_images:1,editing:{max_input_images:4,masks:false},variants:[{size:provider==='openai'?'64x64':'1K',quality:provider==='openai'?'medium':'',aspect_ratio:provider==='gemini'?'1:1':'',price_micros:100000,edit_price_micros:200000}]};
      if(provider==='gemini')image.conversation={max_turns:3};
      await api(page,'POST','/api/models',{name,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{image_generation:image},routes:[[{channel_id:channel.id,weight:100,upstream_model:'fixture-main-model'}]]});
    }
    await page.reload();await page.locator('a[href="#/admin/models"]').first().click();await page.locator(`[data-act=pickModel][data-id="${names[0]}"]`).click();
    await page.locator(`[data-act=openOv][data-t=model][data-id="${names[0]}"]`).click();
    await page.locator('[name=image_api]').selectOption('responses');await page.locator('[name=image_tool_model]').fill('fixture-image-tool');
    await page.locator('[name=image_conversation_enabled]').check();await page.locator('[name=image_conversation_turns]').fill('3');
    await page.locator('button[form=ovf]').click();await expect(page.locator('[name=image_api]')).toHaveCount(0);
    const saved=(await api(page,'GET',`/api/models/${names[0]}`)).item.config.image_generation;
    expect(saved.responses.tool_model).toBe('fixture-image-tool');expect(saved.conversation.max_turns).toBe(3);
    await page.locator('a[href="#/admin/play"]').first().click();await page.locator('[data-sel=playMode]').selectOption('image');await page.locator('[data-sel=playModel]').selectOption(names[0]);
    let previous;
    for(let turn=1;turn<=3;turn++){
      if(turn>1)await page.locator('[data-act=playContinueImage]').click();
      await page.locator('[data-keep=playPrompt]').fill(turn===1?'一片绿色叶子':`第 ${turn} 轮，增加露水`);
      const wait=page.waitForResponse(response=>new URL(response.url()).pathname==='/api/play');
      await page.locator('[data-act=playRun]').click();const response=await wait;expect(response.status()).toBe(200);const result=await response.json();
      await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('[data-testid=generated-image]')).toHaveCount(1);
      await expect(page.locator('.play-meta')).toContainText(turn===1?'$0.100000':'$0.200000');
      await expect(page.locator('[data-testid=image-conversation]')).toContainText(`已完成 ${turn} / 3 轮`);
      const sent=await (await page.request.get(process.env.MOCK_UPSTREAM_URL+'/last-image-request')).json();
      expect(sent.path).toBe('/v1/responses');expect(sent.body.model).toBe('fixture-main-model');expect(sent.body.tools[0].model).toBe('fixture-image-tool');expect(sent.body.max_tool_calls).toBe(1);
      expect(sent.body.previous_response_id).toBe(previous);previous=result.id;
    }
    await expect(page.locator('[data-act=playContinueImage]')).toBeDisabled();
    const logs=(await api(page,'GET','/api/logs?model='+names[0])).items;
    expect(logs.map(l=>l.billed_micros)).toEqual([200000,200000,100000]);expect(logs[0].price_snapshot.image.turn).toBe(3);
    await page.screenshot({path:'artifacts/image-conversation-desktop.png',fullPage:true});
    await page.locator('[data-act=playNewConversation]').click();await expect(page.locator('[data-testid=generated-image]')).toHaveCount(0);await expect(page.locator('[data-sel=playImageOperation]')).toHaveValue('generate');

    const password=randomBytes(18).toString('hex'),email=`conversation-${suffix}@example.test`;
    const user=(await api(page,'POST','/api/users',{name:'图片对话用户',email,password})).item;
    await api(page,'POST','/api/wallet/adjust',{user_id:user.id,amount_micros:2000000,note:'图片对话验收',operation_id:randomUUID()});
    const mobile=await context.newPage();watch(mobile);mobile.on('pageerror',error=>errors.push(error.message));await login(mobile,email,password);
    await navTo(mobile,'#/user/play');await mobile.locator('[data-sel=playMode]').selectOption('image');await mobile.locator('[data-sel=playModel]').selectOption(names[1]);
    for(let turn=1;turn<=2;turn++){
      if(turn>1)await mobile.locator('[data-act=playContinueImage]').click();
      await mobile.locator('[data-keep=playPrompt]').fill(turn===1?'一个苹果':'把背景改成蓝色');
      const received=mobile.waitForResponse(response=>new URL(response.url()).pathname==='/api/play');
      await mobile.locator('[data-act=playRun]').click();const reply=await received;expect(reply.status(),`Gemini round ${turn}: ${await reply.text()}`).toBe(200);
      await expect(mobile.locator('[data-testid=generated-image]'),`Gemini round ${turn}`).toHaveCount(1);await expect(mobile.locator('[data-act=playRun]')).toBeEnabled();
      await expect(mobile.locator('[data-testid=image-conversation]')).toContainText(`已完成 ${turn} / 3 轮`);
    }
    const sent=await (await page.request.get(process.env.MOCK_UPSTREAM_URL+'/last-image-request')).json();
    expect(sent.body.contents.map(v=>v.role)).toEqual(['user','model','user']);
    expect(sent.body.contents[1].parts[1].thoughtSignature).toBe('local-image-conversation-signature');
    const own=(await api(mobile,'GET','/api/logs?model='+names[1])).items[0];expect(own.billed_micros).toBe(200000);expect(own.cost_micros).toBeUndefined();expect(own.usage.turn).toBe(2);
    await expect(mobile.locator('.play-preview')).not.toContainText('暂无可用渠道');
    await mobile.screenshot({path:'artifacts/image-conversation-mobile.png',fullPage:true});
    await logoutNav(mobile);await login(mobile,email,password);await navTo(mobile,'#/user/play');await expect(mobile.locator('[data-act=playContinueImage]')).toHaveCount(0);await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(0);
    // Delegated billing identity must invalidate even a successful pending display.
    await page.reload();await page.locator('a[href="#/admin/play"]').first().click();await page.locator('[data-sel=playMode]').selectOption('image');await page.locator('[data-sel=playModel]').selectOption(names[0]);
    await page.locator('[data-keep=playPrompt]').fill('新图');await page.locator('[data-act=playRun]').click();await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('[data-act=playContinueImage]')).toHaveCount(1);
    await page.locator('[data-sel=playUser]').selectOption(user.id);await expect(page.locator('[data-testid=generated-image]')).toHaveCount(0);await expect(page.locator('[data-act=playContinueImage]')).toHaveCount(0);
    expect(errors).toEqual([]);
  }catch(error){
    const state=[];
    for(const current of [page,...context.pages()])state.push(await current.evaluate(()=>({role:S.role,model:S.playModel,mode:S.playMode,playing:S.playing,user:S.playUser,account:API.user?.id,channel:S.playCh,generation:UI.playGeneration,meta:S.playMeta,images:S.playImages.length,history:S.playImageConversation?{turn:S.playImageConversation.turn,model:S.playImageConversation.model,user:S.playImageConversation.user}:null,alerts:[...document.querySelectorAll('[role=alert],#toasts')].map(el=>el.textContent)})).catch(()=>({closed:true})));
    await fs.writeFile('artifacts/image-conversation-browser-diagnostic.json',JSON.stringify({error:String(error),state,timings,pending:[...active.values()]},null,2));throw error;
  }finally{await context.close();for(const id of channels)await api(page,'DELETE',`/api/channels/${id}`);}
});

test('简单生图只填单价，批量导入、说明和原生 JSON 可用且文本模型保持原配置',async({page,browser})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),name=`simple-image-${suffix}`,textName=`simple-text-${suffix}`,channels=[];
  const owner=(await api(page,'GET','/api/auth/me')).user.id;
  await api(page,'POST','/api/wallet/adjust',{user_id:owner,amount_micros:3000000,note:'简单生图验收',operation_id:randomUUID()});
  const mobileContext=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN',viewport:{width:390,height:844}});
  try{
    const channel=(await api(page,'POST','/api/channels',{name:`simple-channel-${suffix}`,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['simple-local-key'],config:{guard:false,available_models:['fixture-simple-image']}})).item;channels.push(channel.id);
    const text=(await api(page,'POST','/api/models',{name:textName,prices:{input:1000000,output:2000000,cache_read:1000000,cache_write:1000000},capabilities:['stream'],config:{description:'Existing text description'},routes:[[{channel_id:channel.id,upstream_model:'fixture-chat',weight:100}]]})).item;
    await page.reload();await page.locator('a[href="#/admin/models"]').first().click();
    // Real channel onboarding uses a one-price image mode; text remains default.
    await page.locator('[data-act=openOnboard]').click();await page.locator('[data-ob-ch]').selectOption(channel.id);
    await expect(page.locator('[data-ob="0.purpose"]')).toHaveValue('text');
    await page.locator('[data-act=obImagePurpose]').click();
    await expect(page.locator('[data-ob="0.purpose"]')).toHaveValue('image');
    await page.locator('[data-ob="0.publicName"]').fill(name);
    await page.locator('[data-ob="0.imagePrice"]').fill('0.12');await expect(page.locator('[data-ob="0.imagePrice"]')).toHaveValue('0.12');
    await page.locator('[data-act=obSubmit]').click();await expect(page.locator('[data-act=obSubmit]')).toHaveCount(0);
    let saved=(await api(page,'GET',`/api/models/${name}`)).item;
    expect(saved.config.image_generation.mode).toBe('passthrough');expect(saved.config.image_generation.price_micros).toBe(120000);
    expect(saved.routes[0][0].channel_id).toBe(channel.id);
    expect((await api(page,'GET',`/api/models/${textName}`)).item).toEqual(text);
    await page.locator(`[data-act=pickModel][data-id="${name}"]`).click();await page.locator(`[data-act=openOv][data-t=model][data-id="${name}"]`).click();
    await expect(page.locator('[name=image_pricing_mode]')).toHaveValue('passthrough');await expect(page.locator('[name=image_tool_model]')).toHaveCount(0);
    await page.locator('[name=image_price]').fill('0.130001');await page.getByRole('dialog').screenshot({path:'artifacts/image-simple-model-form.png'});await page.locator('[data-act=imageDescription][data-api=responses]').click();
    await page.locator('button[form=ovf]').click();await expect(page.locator('[name=image_price]')).toHaveCount(0);
    saved=(await api(page,'GET',`/api/models/${name}`)).item;expect(saved.config.description).toContain('POST /v1/responses');
    expect(saved.config.image_generation.price_micros).toBe(130001);expect(saved.config.image_generation.edit_price_micros).toBeUndefined();
    await page.locator('a[href="#/admin/play"]').first().click();await page.locator('[data-sel=playMode]').selectOption('image');await page.locator('[data-sel=playModel]').selectOption(name);
    await page.locator('.model-instructions summary').click();await expect(page.locator('.model-instructions pre')).toContainText('POST /v1/responses');
    await page.locator('[data-keep=playPrompt]').fill('A leaf');await page.locator('[data-act=playImageJSON]').click();
    const request={model:name,prompt:'blue leaf',size:'auto',quality:'auto',vendor_options:{seed:3},n:2};
    await page.locator('[data-keep=playRequestJSON]').fill(JSON.stringify(request));
    let wait=page.waitForResponse(response=>new URL(response.url()).pathname==='/api/play');await page.locator('[data-act=playRun]').click();expect((await wait).status()).toBe(200);
    await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('[data-testid=generated-image]')).toHaveCount(2);await expect(page.locator('.play-meta')).toContainText('$0.260002');
    const sent=await(await page.request.get(process.env.MOCK_UPSTREAM_URL+'/last-image-request')).json();expect(sent.body.quality).toBe('auto');expect(sent.body.vendor_options).toEqual({seed:3});
    await page.screenshot({path:'artifacts/image-simple-desktop.png',fullPage:true});
    // The same simple public model accepts Responses without a fixed tool model.
    await page.locator('[data-sel=playImageAPI]').selectOption('responses');await page.locator('[data-keep=playPrompt]').fill('A leaf');
    for(let turn=1;turn<=2;turn++){
      if(turn>1){await page.locator('[data-act=playContinueImage]').click();await page.locator('[data-keep=playPrompt]').fill('Make it blue');}
      wait=page.waitForResponse(response=>new URL(response.url()).pathname==='/api/play');await page.locator('[data-act=playRun]').click();expect((await wait).status()).toBe(200);
      await expect(page.locator('[data-act=playRun]')).toBeEnabled();await expect(page.locator('[data-testid=image-conversation]')).toContainText(`已完成 ${turn} / 4 轮`);await expect(page.locator('.play-meta')).toContainText('$0.130001');
    }
    const gemini=(await api(page,'POST','/api/channels',{name:`simple-gemini-${suffix}`,protocol:'gemini',base_url:process.env.MOCK_UPSTREAM_URL,keys:['simple-gemini-key'],config:{guard:false}})).item;channels.push(gemini.id);
    const geminiName=`simple-gemini-${suffix}`;
    await api(page,'POST','/api/models',{name:geminiName,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:[],routes:[[{channel_id:gemini.id,upstream_model:'fixture-simple-gemini',weight:100}]]});
    const password=randomBytes(18).toString('hex'),email=`simple-${suffix}@example.test`;
    const user=(await api(page,'POST','/api/users',{name:'简单生图用户',email,password})).item;await api(page,'POST','/api/wallet/adjust',{user_id:user.id,amount_micros:1000000,note:'简单生图验收',operation_id:randomUUID()});
    // Change a previously ordinary public model through the actual model form.
    await page.reload();await page.locator('a[href="#/admin/models"]').first().click();await page.locator(`[data-act=pickModel][data-id="${geminiName}"]`).click();await page.locator(`[data-act=openOv][data-t=model][data-id="${geminiName}"]`).click();
    await page.locator('[name=image_provider]').click();await page.locator('#selpop').getByRole('option',{name:'Gemini 文生图（按张）',exact:true}).click();
    await page.locator('[name=image_price]').fill('0.1');await page.locator('[data-act=imageDescription]').first().click();await page.locator('button[form=ovf]').click();await expect(page.locator('[name=image_price]')).toHaveCount(0);
    const mobile=await mobileContext.newPage();mobile.on('pageerror',error=>errors.push(error.message));await login(mobile,email,password);
    await navTo(mobile,'#/user/play');await mobile.locator('[data-sel=playMode]').selectOption('image');await mobile.locator('[data-sel=playModel]').selectOption(geminiName);
    await mobile.locator('[data-act=playImageJSON]').click();
    await mobile.locator('[data-keep=playRequestJSON]').fill(JSON.stringify({model:geminiName,contents:[{role:'user',parts:[{text:'A leaf'}]}],generationConfig:{responseModalities:['TEXT','IMAGE'],imageConfig:{imageSize:'auto',aspectRatio:'auto'},thinkingConfig:{includeThoughts:true}}}));
    wait=mobile.waitForResponse(response=>new URL(response.url()).pathname==='/api/play');await mobile.locator('[data-act=playRun]').click();expect((await wait).status()).toBe(200);
    await expect(mobile.locator('[data-act=playRun]')).toBeEnabled();await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(1);await expect(mobile.locator('.play-meta')).toContainText('$0.100000');
    const own=(await api(mobile,'GET','/api/logs')).items[0];expect(own.cost_micros).toBeUndefined();expect(own.price_snapshot.image.passthrough).toBe(true);
    await mobile.screenshot({path:'artifacts/image-simple-mobile.png',fullPage:true});
    await mobile.locator('[data-act=playClear]').click();await expect(mobile.locator('[data-keep=playRequestJSON]')).toHaveCount(0);await expect(mobile.locator('[data-testid=generated-image]')).toHaveCount(0);
    expect(errors).toEqual([]);
  }finally{await mobileContext.close();for(const id of channels)await api(page,'DELETE',`/api/channels/${id}`);}
});

test('生图弹窗按供应商精准显示示例按钮、预警不兼容路由并在切换计价模式时保留单价',async({page})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),name=`img-ux-${suffix}`;
  const oaCh=(await api(page,'POST','/api/channels',{name:`img-ux-oa-${suffix}`,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['img-ux-fixture-key']})).item;
  await api(page,'POST','/api/models',{name,prices:{input:1000000,output:2000000,cache_read:0,cache_write:0},capabilities:['stream'],routes:[[{channel_id:oaCh.id,upstream_model:'fixture-image',weight:100}]]});
  try{
    await page.reload();
    await page.locator('a[href="#/admin/models"]').first().click();
    await page.locator(`[data-act=pickModel][data-id="${name}"]`).click();
    await page.locator(`[data-act=openOv][data-t=model][data-id="${name}"]`).click();
    const form=page.locator('form[data-form=modelDo]');
    // Text model: text-only visible, image description buttons hidden & empty
    await expect(form.locator('[data-text-only]')).toBeVisible();
    await expect(form.locator('[data-image-description]')).toBeHidden();
    await expect(form.locator('[data-act=imageDescription]')).toHaveCount(0);

    // Switch to OpenAI image: text-only hidden, both Images & Responses buttons visible, no conflict with OpenAI channel
    await form.locator('[name=image_provider]').selectOption('openai');
    await expect(form.locator('[data-text-only]')).toBeHidden();
    await expect(form.locator('[data-image-description]')).toBeVisible();
    await expect(form.locator('[data-act=imageDescription][data-api=images]')).toBeVisible();
    await expect(form.locator('[data-act=imageDescription][data-api=responses]')).toBeVisible();
    await expect(form.locator('[data-image-route-conflict] .note.warn')).toHaveCount(0);

    // Clicking Images example twice does not duplicate; Responses example appends
    await form.locator('[data-act=imageDescription][data-api=images]').click();
    const afterFirst=await form.locator('[name=description]').inputValue();
    expect(afterFirst).toContain('POST /v1/images/generations');
    await form.locator('[data-act=imageDescription][data-api=images]').click();
    await expect(form.locator('[name=description]')).toHaveValue(afterFirst);
    await form.locator('[data-act=imageDescription][data-api=responses]').click();
    const afterSecond=await form.locator('[name=description]').inputValue();
    expect(afterSecond).toContain('POST /v1/responses');

    // Simple -> Advanced -> Simple preserves generation & edit prices
    await form.locator('[name=image_price]').fill('0.15');
    await form.locator('[data-image-pricing] summary').click();
    await form.locator('[name=image_edit_price]').fill('0.25');
    await form.locator('[name=image_pricing_mode]').selectOption('configured');
    await expect(form.locator('[data-image-field=price]').first()).toHaveValue('0.15');
    await expect(form.locator('[name=image_edit_enabled]')).toBeChecked();
    await expect(form.locator('[data-image-field=edit_price]').first()).toHaveValue('0.25');
    await form.locator('[name=image_pricing_mode]').selectOption('passthrough');
    await expect(form.locator('[name=image_price]')).toHaveValue('0.15');
    await expect(form.locator('[name=image_edit_price]')).toHaveValue('0.25');

    // Switch to Gemini image: only Gemini button visible (no Responses), conflict warning shown for OpenAI channel
    await form.locator('[name=image_provider]').selectOption('gemini');
    await expect(form.locator('[data-act=imageDescription][data-api=gemini]')).toBeVisible();
    await expect(form.locator('[data-act=imageDescription][data-api=responses]')).toHaveCount(0);
    await expect(form.locator('[data-image-route-conflict] .note.warn')).toContainText(`img-ux-oa-${suffix}`);

    await page.locator('#overlay button[data-act=closeOv]').first().click();
    expect(errors).toEqual([]);
  }finally{
    const token=(await api(page,'GET','/api/auth/me')).csrf_token;
    await page.request.fetch(`/api/models/${encodeURIComponent(name)}`,{method:'DELETE',headers:{'X-CSRF-Token':token}}).catch(()=>{});
    await api(page,'DELETE',`/api/channels/${oaCh.id}`);
  }
});

test('管理员调试台与日志可见脱敏上游诊断，普通用户仅见客户端报错',async({page,browser})=>{
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await login(page,process.env.APP_TEST_ADMIN_EMAIL,process.env.APP_TEST_ADMIN_PASSWORD);
  const suffix=randomUUID().slice(0,8),name=`img-diag-${suffix}`;
  const owner=(await api(page,'GET','/api/auth/me')).user.id;
  await api(page,'POST','/api/wallet/adjust',{user_id:owner,amount_micros:2000000,note:'生图错误诊断验收',operation_id:randomUUID()});
  const ch=(await api(page,'POST','/api/channels',{name:`img-diag-ch-${suffix}`,protocol:'openai',base_url:process.env.MOCK_UPSTREAM_URL,keys:['diag-fixture-key'],config:{guard:false}})).item;
  await api(page,'POST','/api/models',{name,prices:{input:0,output:0,cache_read:0,cache_write:0},capabilities:['image_generation'],config:{image_generation:{mode:'passthrough',provider:'openai',price_micros:100000,max_images:4}},routes:[[{channel_id:ch.id,weight:100,upstream_model:'fixture-url-only-image'}]]});
  const password=randomBytes(18).toString('hex'),email=`img-diag-${suffix}@example.test`;
  const user=(await api(page,'POST','/api/users',{name:'生图普通用户',email,password})).item;
  await api(page,'POST','/api/wallet/adjust',{user_id:user.id,amount_micros:2000000,note:'生图错误诊断验收',operation_id:randomUUID()});
  const userCtx=await browser.newContext({baseURL:process.env.APP_TEST_URL,locale:'zh-CN',viewport:{width:1280,height:800}});
  try{
    // Admin playground: sees sanitized client error + admin-only diagnostic box + log drawer detail.
    await page.reload();
    await page.locator('a[href="#/admin/play"]').first().click();
    await page.locator('[data-sel=playMode]').selectOption('image');
    await page.locator('[data-sel=playModel]').selectOption(name);
    await page.locator('[data-keep=playPrompt]').fill('画一片叶子');
    const adminWait=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/play');
    await page.locator('[data-act=playRun]').click();
    expect((await adminWait).status()).toBe(502);
    await expect(page.locator('[data-act=playRun]')).toBeEnabled();
    const diag=page.locator('[data-testid=play-admin-error]');
    await expect(diag).toBeVisible();
    await expect(diag).toContainText('invalid_image_response');
    await expect(diag).toContainText('上游 HTTP 200');
    await expect(diag).toContainText('b64_json');
    await expect(diag).not.toContainText('mock-secret-url-token');
    await diag.locator('[data-act=openOv][data-t=log]').click();
    await expect(page.locator('#overlay')).toContainText('上游原始报错');
    await expect(page.locator('#overlay')).toContainText('b64_json');
    await expect(page.locator('#overlay')).not.toContainText('mock-secret-url-token');
    await page.locator('#overlay button[data-act=closeOv]').first().click();

    // Ordinary user playground: sees client error only, never admin diagnostic box or raw upstream details.
    const uPage=await userCtx.newPage();uPage.on('pageerror',error=>errors.push(error.message));
    await login(uPage,email,password);
    await uPage.locator('a[href="#/user/play"]').first().click();
    await uPage.locator('[data-sel=playMode]').selectOption('image');
    await uPage.locator('[data-sel=playModel]').selectOption(name);
    await uPage.locator('[data-keep=playPrompt]').fill('画一片叶子');
    const userWait=uPage.waitForResponse(r=>new URL(r.url()).pathname==='/api/play');
    await uPage.locator('[data-act=playRun]').click();
    expect((await userWait).status()).toBe(502);
    await expect(uPage.locator('[data-act=playRun]')).toBeEnabled();
    await expect(uPage.locator('#play-out [role=alert]')).toBeVisible();
    await expect(uPage.locator('[data-testid=play-admin-error]')).toHaveCount(0);
    await expect(uPage.locator('#play-out')).not.toContainText('b64_json');
    await expect(uPage.locator('#play-out')).not.toContainText('mock-secret-url-token');
    await uPage.locator('a[href="#/user/logs"]').first().click();
    await uPage.locator('tr[data-act=openOv][data-t=log]').first().click();
    await expect(uPage.locator('#overlay')).toContainText('返回给客户端');
    await expect(uPage.locator('#overlay')).not.toContainText('上游原始报错');
    await expect(uPage.locator('#overlay')).not.toContainText('b64_json');
    await expect(uPage.locator('#overlay')).not.toContainText('mock-secret-url-token');
    expect(errors).toEqual([]);
  }finally{
    await userCtx.close();
    const token=(await api(page,'GET','/api/auth/me')).csrf_token;
    await page.request.fetch(`/api/models/${encodeURIComponent(name)}`,{method:'DELETE',headers:{'X-CSRF-Token':token}}).catch(()=>{});
    await api(page,'DELETE',`/api/channels/${ch.id}`);
  }
});
