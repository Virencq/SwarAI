"use strict";
const $=id=>document.getElementById(id);
let credential="",authMode="",epoch=0,busy=false,orgOffset=0,actOffset=0,keyOffset=0,customerOffset=0,selected=null,more={};
const status=message=>$("status").textContent=message;
const adminSessionKey="swarai.admin.session",adminViewKey="swarai.admin.view";
function stored(key){try{return sessionStorage.getItem(key)||"";}catch{return "";}}
function remember(key,value){try{if(value)sessionStorage.setItem(key,value);else sessionStorage.removeItem(key);}catch{}}
function validSession(token){return typeof token==="string"&&/^[a-f0-9]{64}$/i.test(token);}
function clearCode(){$("code").value="";$("activationCode").hidden=true;}
function lock(){epoch++;credential="";authMode="";remember(adminSessionKey,"");remember(adminViewKey,"");$("credential").value="";$("adminPassword").value="";clearCode();selected=null;orgOffset=actOffset=keyOffset=customerOffset=0;more={};for(const id of ["metrics","services","runtime","resourceCards","latencyTable","activations","organizations","keys","customers","voiceList"])$(id).replaceChildren();$("keyPanel").hidden=true;$("workspace").hidden=true;$("login").hidden=false;$("lock").hidden=true;$("signedInAs").textContent="Administrator";status("Signed out.");}
async function signOut(){
 const token=credential, mode=authMode;
 lock();
 if(mode==="session"&&token){try{const response=await fetch("/account/logout",{method:"POST",headers:{Authorization:"Bearer "+token},cache:"no-store",credentials:"omit"});if(!response.ok)throw Error();}catch{status("Local session cleared; server logout could not be confirmed.");}}
}
function view(name){
 if(!credential||!["overview","customers","organizations","voices","runtime","commercial"].includes(name))return;
 if(authMode==="session")remember(adminViewKey,name);
 for(const panel of document.querySelectorAll(".page"))panel.hidden=panel.id!=="view-"+name;
 for(const button of document.querySelectorAll(".navitem[data-view]")){
  if(button.dataset.view===name)button.setAttribute("aria-current","page");else button.removeAttribute("aria-current");
 }
}
for(const button of document.querySelectorAll("[data-view]"))button.addEventListener("click",()=>view(button.dataset.view));

async function request(path,body){
 if(!credential)throw Error("Unlock first");
 const version=epoch;
 const r=await fetch(path,{method:body===undefined?"GET":"POST",headers:{Authorization:"Bearer "+credential,...(body===undefined?{}:{"Content-Type":"application/json"})},body:body===undefined?undefined:JSON.stringify(body),cache:"no-store",credentials:"omit"});
 if(version!==epoch)throw Error("Dashboard locked");
 if(!r.ok){if(r.status===401||r.status===403)lock();const data=await r.json().catch(()=>({}));throw Error(data.message||"Request failed (HTTP "+r.status+")");}
 return r.status===204?null:r.json();
}
function controls(){for(const b of document.querySelectorAll("button,input"))b.disabled=busy&&b.id!=="lock";for(const [prefix,offset] of [["org",orgOffset],["act",actOffset],["key",keyOffset],["customer",customerOffset]]){$(prefix+"Prev").disabled=busy||offset===0;$(prefix+"Next").disabled=busy||!more[prefix];}}
async function run(fn){if(busy)return;busy=true;controls();try{await fn();}catch(e){status(e.message);}finally{busy=false;controls();}}
function entry(title,detail){const row=document.createElement("div");row.className="entry";const h=document.createElement("strong");h.textContent=title;const p=document.createElement("p");p.textContent=detail;row.append(h,p);return row;}
function action(row,label,fn){const b=document.createElement("button");b.className="secondary";b.textContent=label;b.onclick=()=>void run(fn);row.append(b);}
function empty(id,rows){$(id).replaceChildren();if(!rows.length)$(id).textContent="No records on this page.";}
async function overview(){
 const data=await request("/v1/admin/overview");
 $("metrics").replaceChildren();
 for(const [label,value] of [["Customers",data.users],["Pending activation",data.pending_activation],["Organizations",data.organizations],["Disabled organizations",data.disabled_organizations],["Active API keys",data.active_keys]]){
  const card=document.createElement("div");card.className="card metric";const number=document.createElement("strong");number.textContent=String(value);card.append(number,document.createTextNode(label));$("metrics").append(card);
 }
 const h=data.health;
 $("services").replaceChildren();
 for(const [label,value,configured] of [["TTS engine",h.tts_configured?(h.tts_engine||"Configured"):"Not configured",h.tts_configured],["STT engine",h.stt_configured?(h.stt_engine||"Configured"):"Not configured",h.stt_configured],["LLM engine",h.llm_configured?"Configured":"Not configured",h.llm_configured],["Free session slots",h.available_session_slots,null],["Free inference slots",h.available_inference_slots,null]]){
  const box=document.createElement("div");box.className="service";const title=document.createElement("span");title.className="muted";title.textContent=label;const number=document.createElement("strong");number.textContent=String(value);if(configured!==null)number.dataset.state=configured?"ok":"off";box.append(title,number);$("services").append(box);
 }
}
async function runtime(){
 const current=epoch;
 const results=await Promise.allSettled([request("/v1/metrics/latency"),request("/v1/metrics/resources")]);
 if(!credential||current!==epoch)return;
 const latency=results[0].status==="fulfilled"?results[0].value:null, resources=results[1].status==="fulfilled"?results[1].value:null;
 $("runtime").textContent=JSON.stringify({latency:latency||"Unavailable",resources:resources||"Unavailable"},null,2);
 const root=$("resourceCards");root.replaceChildren();
 const number=v=>Number.isFinite(v)?String(v):"—",memory=v=>Number.isFinite(v)?(v/1048576).toFixed(1)+" MiB":"—";
 for(const [label,value] of [["API memory",memory(resources?.process?.resident_bytes)],["Peak API memory",memory(resources?.process?.peak_resident_bytes)],["API threads",number(resources?.process?.threads)],["Free TTS slots",number(resources?.available_tts_slots)],["Free STT slots",number(resources?.available_stt_slots)],["Free realtime slots",number(resources?.available_session_slots)]]){
  const card=document.createElement("article");card.className="card";const title=document.createElement("p");title.textContent=label;const val=document.createElement("div");val.className="telemetry-value";val.textContent=value;card.append(title,val);root.append(card);
 }
 const dest=$("latencyTable");dest.replaceChildren();
 if(!latency?.metrics){dest.textContent="Latency telemetry unavailable.";return;}
 const table=document.createElement("table");table.className="telemetry-table";const head=table.createTHead().insertRow(),body=table.createTBody();
 const columns=[...new Set(Object.values(latency.metrics).flatMap(v=>v&&typeof v==="object"?Object.keys(v):[]))];
 for(const label of ["Measurement",...columns]){const c=document.createElement("th");c.textContent=label.replaceAll("_"," ");head.append(c);}
 for(const [name,values] of Object.entries(latency.metrics)){const row=body.insertRow();row.insertCell().textContent=name.replaceAll("_"," ");if(!columns.length){row.insertCell().textContent="No samples";}else for(const column of columns)row.insertCell().textContent=number(values?.[column]);}
 if(!columns.length){const c=document.createElement("th");c.textContent="Status";head.append(c);}dest.append(table);
}
async function customers(){
 const data=await request("/v1/admin/customers?offset="+customerOffset);more.customer=data.has_more;empty("customers",data.users);
 for(const user of data.users){
  const state=user.disabled_at?"Disabled":user.email_verified_at?"Verified":"Pending activation";
  const row=entry(user.email,state+" · "+user.memberships+" workspace(s) · Registered "+new Date(user.created_at*1000).toLocaleString());$("customers").append(row);
 }
}
async function voices(){
 const data=await request("/v1/admin/voices");$("voiceList").replaceChildren();
 if(!data.voices.length){$("voiceList").textContent="No installed voice profiles.";return;}
 for(const voice of data.voices){
  const card=document.createElement("article");card.className="card voicecard";
  const title=document.createElement("h2");title.textContent=voice.voice_id;
  const nameLabel=document.createElement("label");nameLabel.textContent="Display name";const name=document.createElement("input");name.type="text";name.value=voice.display_name;name.maxLength=100;nameLabel.append(name);
  const enabledLabel=document.createElement("label");const enabled=document.createElement("input");enabled.type="checkbox";enabled.checked=voice.enabled;enabledLabel.append(enabled,"Enabled");
  const save=document.createElement("button");save.textContent="Save changes";save.onclick=()=>void run(async()=>{await request("/v1/admin/voices",{voice_id:voice.voice_id,display_name:name.value,enabled:enabled.checked});status("Voice settings saved.");await voices();});
  card.append(title,nameLabel,enabledLabel,save);$("voiceList").append(card);
 }
}

async function activations(){
 const data=await request("/v1/admin/activations?offset="+actOffset);more.act=data.has_more;empty("activations",data.users);
 for(const user of data.users){
  const row=entry(user.email,"Registered "+new Date(user.created_at*1000).toLocaleString());
  action(row,"Issue verification code",async()=>{clearCode();const result=await request("/v1/admin/activations/issue",{user_id:user.user_id});if(!result.verification_token)throw Error("Account no longer requires activation.");$("code").value=result.verification_token;$("activationCode").hidden=false;status("Code expires in one hour. Deliver securely to "+user.email+".");});$("activations").append(row);
 }
}
async function organizations(){
 const data=await request("/v1/admin/organizations?offset="+orgOffset);more.org=data.has_more;empty("organizations",data.organizations);
 for(const org of data.organizations){
  const row=entry(org.name,(org.disabled_at?"Disabled":"Active")+" · "+org.members+" member(s)");
  action(row,"API keys",async()=>{selected=org;keyOffset=0;await keys();$("keyPanel").hidden=false;});
  action(row,org.disabled_at?"Enable":"Disable",async()=>{if(!confirm((org.disabled_at?"Enable ":"Disable ")+org.name+"?"))return;const data=await request("/v1/admin/organizations/status",{organization_id:org.id,disabled:!org.disabled_at});if(!data.changed)throw Error("Organization not found.");await organizations();await overview();status("Organization status updated.");});
  $("organizations").append(row);
 }
}
async function keys(){
 if(!selected)return;
 const data=await request("/v1/admin/keys?organization_id="+encodeURIComponent(selected.id)+"&offset="+keyOffset);more.key=data.has_more;empty("keys",data.keys);$("keyTitle").textContent=selected.name+" · API keys";
 for(const key of data.keys){
  const expired=key.expires_at!==null&&key.expires_at*1000<=Date.now();
  const row=entry(key.label,(key.deleted_at?"Deleted":key.revoked_at?"Revoked":expired?"Expired":"Active")+" · Expires "+(key.expires_at?new Date(key.expires_at*1000).toLocaleString():"Never"));
  if(!key.revoked_at)action(row,"Revoke key",async()=>{if(!confirm("Revoke this API key?"))return;const result=await request("/v1/admin/keys/revoke",{organization_id:selected.id,key_id:key.id});if(!result.changed)throw Error("Key already revoked or missing.");await keys();await overview();status("API key revoked.");});
  $("keys").append(row);
 }
}
async function refresh(){await overview();await customers();await activations();await organizations();await voices();await runtime();if(selected)await keys();}
async function enterDashboard(label,restore=false){
 try{
  await refresh();if(!credential)throw Error("Sign in again.");
  $("login").hidden=true;$("workspace").hidden=false;$("lock").hidden=false;$("signedInAs").textContent=label;
  const previous=restore?stored(adminViewKey):"";
  view(["overview","customers","organizations","voices","runtime","commercial"].includes(previous)?previous:"overview");
  if(authMode==="session")remember(adminSessionKey,credential);
  status(restore?"":"Signed in.");
 }catch(e){await signOut();throw e;}
}
$("adminLogin").onsubmit=e=>{e.preventDefault();void run(async()=>{
 const email=$("adminEmail").value.trim(),password=$("adminPassword").value;$("adminPassword").value="";
 const response=await fetch("/admin/login",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({email,password}),cache:"no-store",credentials:"omit"});
 const result=await response.json().catch(()=>({}));if(!response.ok)throw Error(result.message||"Administrator sign-in failed.");
 if(!validSession(result.session_token))throw Error("Invalid administrator session response.");
 credential=result.session_token;authMode="session";await enterDashboard(email);
});};
$("unlock").onsubmit=e=>{e.preventDefault();void run(async()=>{credential=$("credential").value.trim();$("credential").value="";authMode="operator";await enterDashboard("Local operator");});};
$("lock").onclick=()=>void signOut();$("refresh").onclick=()=>void run(refresh);$("refreshRuntime").onclick=()=>void run(runtime);$("dismiss").onclick=clearCode;$("closeKeys").onclick=()=>{selected=null;$("keys").replaceChildren();$("keyPanel").hidden=true;};
$("copy").onclick=async()=>{try{await navigator.clipboard.writeText($("code").value);status("Activation code copied.");}catch{status("Select and copy the activation code manually.");}};
for(const [prefix,get,set,load] of [["customer",()=>customerOffset,v=>customerOffset=v,customers],["org",()=>orgOffset,v=>orgOffset=v,organizations],["act",()=>actOffset,v=>actOffset=v,activations],["key",()=>keyOffset,v=>keyOffset=v,keys]]){
 $(prefix+"Prev").onclick=()=>void run(async()=>{set(Math.max(0,get()-100));await load();});
 $(prefix+"Next").onclick=()=>void run(async()=>{if(more[prefix]){set(get()+100);await load();}});
}
window.addEventListener("pagehide",clearCode);
window.addEventListener("pageshow",event=>{if(event.persisted)location.reload();});
controls();
const restored=stored(adminSessionKey);
if(validSession(restored)){credential=restored;authMode="session";status("Restoring administration session…");void run(()=>enterDashboard("Administrator",true));}
else if(restored)remember(adminSessionKey,"");
