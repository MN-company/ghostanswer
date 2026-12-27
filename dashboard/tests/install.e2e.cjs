"use strict";
// A real installation at https://localhost, made by ./ghostanswer install, seen from a browser.
// No WhatsApp account is linked. Usage: node install.e2e.cjs "<link printed by ./ghostanswer install>"
const assert=require("node:assert/strict");
const path=require("node:path");
const {execFileSync}=require("node:child_process");
const {chromium}=require("playwright");
const origin="https://localhost",link=process.argv[2];
const ghost=(...args)=>execFileSync(path.resolve(__dirname,"../../ghostanswer"),args,{encoding:"utf8",stdio:["ignore","pipe","inherit"]});
const resetLink=text=>text.match(/https:\/\/localhost\/#reset=[A-Za-z0-9_-]{43}/)[0];
const post=async(context,action,args={})=>(await context.request.post(origin+"/api/operator",{headers:{Origin:origin},data:{action,...args}})).status();
(async()=>{
  assert.match(link||"",/^https:\/\/localhost\/#setup=[A-Za-z0-9_-]{43}$/);
  const browser=await chromium.launch({headless:true,args:["--no-sandbox"]});
  const device=()=>browser.newContext({ignoreHTTPSErrors:true,serviceWorkers:"block"});
  const choose=async(url,password)=>{
    const context=await device(),page=await context.newPage();
    await page.goto(url);
    return {context,page,submit:async(field,button)=>{
      for(const id of [].concat(field))await page.locator(id).fill(password);
      await page.locator(button).click();
      await page.locator("#app").waitFor({state:"visible",timeout:30000});
    }};
  };
  try{
    const first=await choose(link,"1234");
    await first.page.waitForFunction(()=>document.querySelector("#login-submit").textContent.includes("Crea password"));
    await first.submit("#login-password","#login-submit");
    assert.equal(await post(first.context,"session_status"),200);

    // Nothing is linked yet: the first page leads to the QR.
    await first.page.locator("#today-alert button").click();
    await first.page.waitForFunction(()=>{const b=document.querySelector("#voice-pair");return b.checkVisibility()&&!b.disabled},null,{timeout:30000});

    const phone=await device();
    assert.notEqual(await post(phone,"session_login",{password:"wrong"}),200,"wrong password");
    assert.equal(await post(phone,"session_login",{password:"1234"}),200,"the same short password works on another device");

    const url=resetLink(ghost("reset-password"));
    const reset=await choose(url,"5678");
    await reset.submit(["#recovery-password","#recovery-confirm"],"#recovery-form button[type=submit]");
    assert.equal(await post(phone,"session_status"),401,"a new password closes the old sessions");
    const again=await device();
    assert.notEqual(await post(again,"session_login",{password:"1234"}),200,"the old password is gone");
    assert.equal(await post(again,"session_login",{password:"5678"}),200);

    const google=await again.request.get(origin+"/oauth/google/callback");
    assert.notEqual(google.status(),404,"the Google callback reaches Ghost");
    assert.equal((await again.request.get(origin+"/v12/health")).status(),404,"internal routes stay private");
    console.log("Installation, first login, second device and password reset work.");
  }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
