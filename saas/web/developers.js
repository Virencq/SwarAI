"use strict";
const $=id=>document.getElementById(id);
let session="",generation=0, busy=false;
const sessionKey="swarai.customer.session",viewKey="swarai.customer.view",orgKey="swarai.customer.org";
function stored(key){try{return sessionStorage.getItem(key)||"";}catch{return "";}}
function remember(key,value){try{if(value)sessionStorage.setItem(key,value);else sessionStorage.removeItem(key);}catch{}}
function validSession(value){return typeof value==="string"&&/^[a-f0-9]{64}$/i.test(value);}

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
function authView(view){
 if(view==="signup"&&$("signupPanel").hidden)view="login";
 const labels={login:["Welcome back","Sign in to your voice workspace."],signup:["Create your account","Set up your organization and request activation."],verify:["Activate your account","Enter the verification code issued by your administrator."]};
 for(const name of Object.keys(labels))$(name).hidden=name!==view;
 for(const button of document.querySelectorAll("[data-auth]"))button.setAttribute("aria-pressed",String(button.dataset.auth===view));
 $("authTitle").textContent=labels[view][0];$("authSubtitle").textContent=labels[view][1];
}
function workspaceView(view){
 if(!["overview","keys","vocabulary","docs"].includes(view)||!session)return;
 remember(viewKey,view);
 for(const name of ["overview","keys","vocabulary","docs"])$("view-"+name).hidden=name!==view;
 for(const button of document.querySelectorAll(".navitem[data-view]")){
  if(button.dataset.view===view)button.setAttribute("aria-current","page");else button.removeAttribute("aria-current");
 }
}
let vocabularyOrg="";
function clearVocabulary(){vocabularyOrg="";$("vocabulary").value="";$("vocabulary").disabled=true;$("saveVocabulary").disabled=true;$("saveVocabulary").dataset.unavailable="true";$("vocabularyStatus").textContent="Load your workspace vocabulary before editing.";}
async function refreshVocabulary(){
 const org=$("org").value,epoch=generation;clearVocabulary();if(!org||!session)return;
 const result=await api("/account/stt/vocabulary?organization_id="+encodeURIComponent(org),{authenticated:true});
 if(epoch!==generation||org!==$("org").value)return;
 vocabularyOrg=org;$("vocabulary").value=result.vocabulary||"";$("vocabulary").disabled=false;$("saveVocabulary").disabled=false;delete $("saveVocabulary").dataset.unavailable;$("vocabularyStatus").textContent="Vocabulary loaded.";
}
function updateOrg(){
 clearVocabulary();
 $("orgName").textContent=$("org").selectedOptions[0]?.textContent||"Workspace";
}
async function refreshHealth(){
 const epoch=generation;
 try{
  const h=await api("/health");
  if(epoch!==generation||!session)return;
  $("languageCount").textContent=Array.isArray(h.tts_languages)?String(h.tts_languages.length):"—";
  $("ttsStatus").textContent=h.tts_configured?(h.tts_engine||"Configured"):"Not configured";
  $("sttStatus").textContent=h.stt_configured?(h.stt_engine||"Configured"):"Not configured";
  $("engineStatus").textContent="API online · "+(h.identity_configured?"Identity configured":"Identity unavailable")+". Audio cache: "+(Number.isFinite(h.tts_cache_entries)?h.tts_cache_entries+" entries":"unavailable")+". Configuration status does not verify audio quality or inference success.";
 }catch(e){
  if(epoch!==generation||!session)return;
  $("languageCount").textContent="—";$("ttsStatus").textContent="Unknown";$("sttStatus").textContent="Unknown";
  $("engineStatus").textContent="Unable to retrieve engine status.";
 }
}
for(const button of document.querySelectorAll("[data-auth]"))button.addEventListener("click",()=>{status("");authView(button.dataset.auth);});
for(const button of document.querySelectorAll("[data-view]"))button.addEventListener("click",()=>{workspaceView(button.dataset.view);if(button.dataset.view==="vocabulary"&&vocabularyOrg!==$("org").value)void run(refreshVocabulary);});
$("reloadVocabulary").onclick=()=>void run(refreshVocabulary);
bindForm("vocabularyForm",async()=>{
 const org=$("org").value,epoch=generation;if(vocabularyOrg!==org)throw Error("Reload vocabulary for this workspace first.");
 const vocabulary=$("vocabulary").value.split(",").map(s=>s.trim()).filter(Boolean).join(", ");
 if(Array.from(vocabulary).length>500||Array.from(vocabulary).some(c=>{const n=c.codePointAt(0);return n<32||(n>=127&&n<=159);}))throw Error("Enter comma-separated terms, up to 500 characters, without control characters.");
 await api("/account/stt/vocabulary",{method:"POST",authenticated:true,body:{organization_id:org,vocabulary}});
 if(epoch!==generation||org!==$("org").value)return;
 $("vocabulary").value=vocabulary;$("vocabularyStatus").textContent="Saved. New transcription requests use these terms.";status("Workspace vocabulary saved.");
});
$("refreshHealth").onclick=()=>void run(refreshHealth);
function clearSecret(){$("secret").value="";if($("newKey").open)$("newKey").close();}
function reset(){generation++;session="";clearVocabulary();for(const key of [sessionKey,viewKey,orgKey])remember(key,"");clearSecret();$("workspace").hidden=true;$("studioLink").hidden=true;$("logout").hidden=true;$("access").hidden=false;$("keys").replaceChildren();$("org").replaceChildren();$("keyCount").textContent="—";$("languageCount").textContent="—";$("orgName").textContent="Workspace";$("ttsStatus").textContent="Checking…";$("sttStatus").textContent="Checking…";$("engineStatus").textContent="Checking local API configuration.";authView("login");}
function setBusy(value){busy=value;for(const el of document.querySelectorAll("button,select,input"))el.disabled=value||el.dataset.unavailable==="true";}
async function run(action){if(busy)return;setBusy(true);try{await action();}catch(e){status(e.message);}finally{setBusy(false);}}
function bindForm(id,action){$(id).addEventListener("submit",e=>{e.preventDefault();void run(action);});}
async function refreshKeys(){
 const org=$("org").value,epoch=generation;
 $("keys").replaceChildren();
 $("keyCount").textContent="—";
 if(!org)return;
 const data=await api("/account/keys?organization_id="+encodeURIComponent(org),{authenticated:true});
 if(epoch!==generation||org!==$("org").value)return;
 $("keyCount").textContent=String(data.keys.filter(key=>!key.revoked_at&&(!key.expires_at||key.expires_at*1000>Date.now())).length);
 if(!data.keys.length){$("keys").textContent="No API keys yet.";return;}
 for(const key of data.keys){
  const row=document.createElement("div");row.className="keyrow";
  const title=document.createElement("strong");title.textContent=key.label;
  const details=document.createElement("p");const expired=key.expires_at!==null&&key.expires_at*1000<=Date.now();
  details.textContent=(key.revoked_at?"Revoked":expired?"Expired":"Active")+" · "+key.scopes.join(", ")+" · Expires "+(key.expires_at?new Date(key.expires_at*1000).toLocaleString():"Never");
  row.append(title,details);
  if(!key.revoked_at&&!expired){
   const copyButton=document.createElement("button");copyButton.type="button";copyButton.className="secondary";copyButton.textContent="Copy API key";
   if(key.copyable===true){
    copyButton.onclick=()=>void run(async()=>{
     const result=await api("/account/keys/copy",{method:"POST",authenticated:true,body:{organization_id:org,key_id:key.id}});
     if(typeof result?.token!=="string"||!/^swk_[a-f0-9]{64}$/i.test(result.token))throw Error("Invalid key response.");
     try{await navigator.clipboard.writeText(result.token);status("API key copied.");}
     catch{$("secret").value=result.token;$("newKey").showModal();$("secret").focus();$("secret").select();status("Select and copy your API key.");}
    });
   }else{
    copyButton.disabled=true;copyButton.dataset.unavailable="true";copyButton.title="This legacy key was issued before copy recovery was enabled. Create a replacement.";
    const note=document.createElement("p");note.className="small";note.textContent="This key cannot be copied again. Create a replacement once to enable copying.";
    row.append(note);
   }
   row.append(copyButton);
  }
  if(!key.revoked_at){const button=document.createElement("button");button.textContent="Revoke";button.className="secondary";button.onclick=()=>void run(async()=>{if(!confirm("Revoke this key? Applications using it will lose access."))return;await api("/account/keys/revoke",{method:"POST",authenticated:true,body:{organization_id:org,key_id:key.id}});clearSecret();await refreshKeys();status("API key revoked.");});row.append(button);}
  const remove=document.createElement("button");remove.type="button";remove.textContent="Delete";remove.className="danger";remove.onclick=()=>void run(async()=>{
   if(!confirm("Delete "+key.label+"? This permanently disables the credential and removes it from your workspace list."))return;
   await api("/account/keys/delete",{method:"POST",authenticated:true,body:{organization_id:org,key_id:key.id}});
   await refreshKeys();status("API key deleted.");
  });row.append(remove);
  $("keys").append(row);
 }
}
async function enterWorkspace(restore=false){
 try{
  const me=await api("/account/me",{authenticated:true});
  $("org").replaceChildren();
  for(const org of me.organizations||[]){if(!["owner","admin"].includes(org.role))continue;$("org").append(new Option(org.name,org.id));}
  if(!$("org").options.length)throw Error("No organization with API key management permissions.");
  const preferred=restore?stored(orgKey):"";
  if(Array.from($("org").options).some(option=>option.value===preferred))$("org").value=preferred;
  remember(orgKey,$("org").value);
  $("access").hidden=true;$("workspace").hidden=false;$("studioLink").hidden=false;$("logout").hidden=false;
  updateOrg();const previous=restore?stored(viewKey):"";workspaceView(["overview","keys","vocabulary","docs"].includes(previous)?previous:"overview");
  await refreshKeys();await refreshHealth();if(previous==="vocabulary")await refreshVocabulary();remember(sessionKey,session);status(restore?"":"Signed in.");
 }catch(e){reset();throw e;}
}
bindForm("login",async()=>{
 const password=$("password").value;$("password").value="";
 const result=await api("/account/login",{method:"POST",body:{email:$("email").value,password}});
 if(!validSession(result.session_token))throw Error("Invalid session response.");
 session=result.session_token;await enterWorkspace();
});
bindForm("signup",async()=>{
 const password=$("signupPassword").value;$("signupPassword").value="";
 await api("/account/register",{method:"POST",body:{email:$("signupEmail").value,password,organization:$("organization").value}});
 $("signup").reset();authView("verify");status("Account created. Ask your administrator to deliver the email verification code before signing in.");
});
bindForm("verify",async()=>{const token=$("verification").value.trim();$("verification").value="";await api("/account/verification/confirm",{method:"POST",body:{token}});authView("login");status("Account verified. You can sign in now.");});
bindForm("issue",async()=>{
 if($("newKey").open)throw Error("Copy or dismiss your previous key first.");
 const scopes=Array.from($("issue").querySelectorAll("input[name=scope]:checked"),el=>el.value);
 if(!scopes.length)throw Error("Choose at least one permission.");
 const result=await api("/account/keys/issue",{method:"POST",authenticated:true,body:{organization_id:$("org").value,label:$("label").value.trim(),scopes,ttl_seconds:Number($("ttl").value)}});
 if(typeof result?.token!=="string"||!/^swk_[a-f0-9]{64}$/i.test(result.token)){await refreshKeys();throw Error("Key was created but the secret was missing from the response. Delete it and create a replacement.");}
 $("secret").value=result.token;$("newKey").showModal();$("secret").focus();$("secret").select();$("label").value="";status("Key created. Copy it now.");
 await refreshKeys();
});
$("org").onchange=()=>void run(async()=>{clearSecret();remember(orgKey,$("org").value);updateOrg();await refreshKeys();if(!$("view-vocabulary").hidden)await refreshVocabulary();});
$("refresh").onclick=()=>void run(refreshKeys);
$("logout").onclick=()=>void run(async()=>{try{localStorage.removeItem("swarai.studio.apiKey");}catch{}try{await api("/account/logout",{method:"POST",authenticated:true});reset();status("Signed out.");}catch(e){reset();throw Error("Local session cleared; server logout not confirmed. "+e.message);}});
$("dismissKey").onclick=()=>{clearSecret();};
$("newKey").addEventListener("cancel",e=>e.preventDefault());
async function copy(value){try{await navigator.clipboard.writeText(value);status("Copied.");}catch{status("Clipboard unavailable. Select and copy the text manually.");}}
$("copyKey").onclick=()=>{const value=$("secret").value;if(!value)return;void copy(value);};
$("copyConfig").onclick=()=>void copy(settings);
window.addEventListener("pagehide",clearSecret);
window.addEventListener("pageshow",event=>{if(event.persisted)location.reload();});
const restored=stored(sessionKey);
if(validSession(restored)){session=restored;status("Restoring your workspace…");void run(()=>enterWorkspace(true));}
else if(restored)remember(sessionKey,"");
void api("/account/browser-config").then(config=>{$("signupPanel").hidden=!config.registration_enabled;if(!config.browser_login_enabled)status("Browser account access is not configured. Contact your administrator.");if(config.registration_enabled===false&&$("login").hidden&&$("verify").hidden)authView("login");}).catch(e=>status(e.message));
