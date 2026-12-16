"use strict";
const $=id=>document.getElementById(id);
let session="",generation=0, busy=false;
const status=message=>$("notice").textContent=message;
const settings="Base URL: "+location.origin+"/v1\nProvider: Speaches\nTTS model: swarai-tts\nSTT model: swarai-stt\nVoice: charvi or satvik\nSTT language: auto\nSpeed: 1.0\nAPI key: your generated key";
$("configuration").textContent=settings;
async function api(path,{method="GET",body,authenticated=false}={}){
 const headers={};
 if(body!==undefined)headers["Content-Type"]="application/json";
 if(authenticated){if(!session)throw Error("Sign in first");headers.Authorization="Bearer "+session;}
 const response=await fetch(path,{method,headers,body:body===undefined?undefined:JSON.stringify(body),cache:"no-store",credentials:"omit"});
 if(!response.ok){const e=await response.json().catch(()=>({}));if(authenticated&&response.status===401)reset();throw Error(e.message||"Request failed (HTTP "+response.status+")");}
 return response.status===204?null:response.json();
}
function clearSecret(){$("secret").value="";$("newKey").hidden=true;}
function reset(){generation++;session="";clearSecret();$("workspace").hidden=true;$("studioLink").hidden=true;$("logout").hidden=true;$("access").hidden=false;$("keys").replaceChildren();$("org").replaceChildren();}
function setBusy(value){busy=value;for(const el of document.querySelectorAll("button,select,input"))el.disabled=value;}
async function run(action){if(busy)return;setBusy(true);try{await action();}catch(e){status(e.message);}finally{setBusy(false);}}
function bindForm(id,action){$(id).addEventListener("submit",e=>{e.preventDefault();void run(action);});}
async function refreshKeys(){
 const org=$("org").value,epoch=generation;
 $("keys").replaceChildren();
 if(!org)return;
 const data=await api("/account/keys?organization_id="+encodeURIComponent(org),{authenticated:true});
 if(epoch!==generation||org!==$("org").value)return;
 if(!data.keys.length){$("keys").textContent="No API keys yet.";return;}
 for(const key of data.keys){
  const row=document.createElement("div");row.className="keyrow";
  const title=document.createElement("strong");title.textContent=key.label;
  const details=document.createElement("p");const expired=key.expires_at!==null&&key.expires_at*1000<=Date.now();
  details.textContent=(key.revoked_at?"Revoked":expired?"Expired":"Active")+" · "+key.scopes.join(", ")+" · Expires "+(key.expires_at?new Date(key.expires_at*1000).toLocaleString():"Never");
  row.append(title,details);
  if(!key.revoked_at){const button=document.createElement("button");button.textContent="Revoke";button.className="secondary";button.onclick=()=>void run(async()=>{if(!confirm("Revoke this key? Applications using it will lose access."))return;await api("/account/keys/revoke",{method:"POST",authenticated:true,body:{organization_id:org,key_id:key.id}});clearSecret();await refreshKeys();status("API key revoked.");});row.append(button);}
  $("keys").append(row);
 }
}
bindForm("login",async()=>{
 const password=$("password").value;$("password").value="";
 const result=await api("/account/login",{method:"POST",body:{email:$("email").value,password}});
 session=result.session_token;
 try{const me=await api("/account/me",{authenticated:true});
 $("org").replaceChildren();
 for(const org of me.organizations||[]){if(!["owner","admin"].includes(org.role))continue;const option=new Option(org.name,org.id);$("org").append(option);}
 if(!$("org").options.length)throw Error("No organization with API key management permissions.");
 $("access").hidden=true;$("workspace").hidden=false;$("studioLink").hidden=false;$("logout").hidden=false;await refreshKeys();status("Signed in. Session credentials stay in this tab only.");
 }catch(e){reset();throw e;}
});
bindForm("signup",async()=>{
 const password=$("signupPassword").value;$("signupPassword").value="";
 await api("/account/register",{method:"POST",body:{email:$("signupEmail").value,password,organization:$("organization").value}});
 $("signup").reset();status("Account created. Ask your administrator to deliver the email verification code before signing in.");
});
bindForm("verify",async()=>{const token=$("verification").value.trim();$("verification").value="";await api("/account/verification/confirm",{method:"POST",body:{token}});status("Account verified. You can sign in now.");});
bindForm("issue",async()=>{
 if(!$("newKey").hidden)throw Error("Copy or dismiss your previous key first.");
 const scopes=Array.from($("issue").querySelectorAll("input[name=scope]:checked"),el=>el.value);
 if(!scopes.length)throw Error("Choose at least one permission.");
 const result=await api("/account/keys/issue",{method:"POST",authenticated:true,body:{organization_id:$("org").value,label:$("label").value.trim(),scopes,ttl_seconds:Number($("ttl").value)}});
 $("secret").value=result.token;$("newKey").hidden=false;$("label").value="";status("Key created. Copy it now.");
 await refreshKeys();
});
$("org").onchange=()=>void run(async()=>{clearSecret();await refreshKeys();});
$("refresh").onclick=()=>void run(refreshKeys);
$("logout").onclick=()=>void run(async()=>{try{await api("/account/logout",{method:"POST",authenticated:true});reset();status("Signed out.");}catch(e){reset();throw Error("Local session cleared; server logout not confirmed. "+e.message);}});
$("dismissKey").onclick=clearSecret;
async function copy(value){try{await navigator.clipboard.writeText(value);status("Copied.");}catch{status("Clipboard unavailable. Select and copy the text manually.");}}
$("copyKey").onclick=()=>void copy($("secret").value);
$("copyConfig").onclick=()=>void copy(settings);
window.addEventListener("pagehide",reset);
void api("/account/browser-config").then(config=>{$("signupPanel").hidden=!config.registration_enabled;if(!config.browser_login_enabled)status("Browser account access is not configured. Contact your administrator.");}).catch(e=>status(e.message));
