const {defineConfig}=require('@playwright/test');
module.exports=defineConfig({
  testDir:'./tests/e2e',workers:1,fullyParallel:false,retries:0,timeout:60000,
  expect:{timeout:10000},reporter:[['list'],['html',{outputFolder:'artifacts/playwright-report',open:'never'}]],
  outputDir:'artifacts/browser-results',
  use:{baseURL:process.env.APP_TEST_URL,headless:true,viewport:{width:1440,height:1000},locale:'zh-CN',timezoneId:'Asia/Shanghai',
    // Trace/network archives would include login credentials and the one-time API key.
    trace:'off',screenshot:'off',video:'off'},
});
