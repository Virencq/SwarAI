"use strict";
const $=id=>document.getElementById(id);
let credential="",epoch=0,busy=false,orgOffset=0,actOffset=0,keyOffset=0,selected=null,more={};
const status=message=>$("status").textContent=message;
function clearCode(){$("code").value="";$("activationCode").hidden=true;}
function lock(){epoch++;credential="";$("credential").value="";clearCode();selected=null;orgOffset=actOffset=keyOffset=0;more={};for(const id of ["metrics","services","runtime","activations","organizations","keys"])$(id).replaceChildren();$("keyPanel").hidden=true;$("workspace").hidden=true;$("login").hidden=false;$("lock").hidden=true;status("Locked");}
async function request(path,body){
 if(!credential)throw Error("Unlock first");
 const version=epoch;
 const r=await fetch(path,{method:body===undefined?"GET":"POST",headers:{Authorization:"Bearer "+credential,...(body===undefined?{}:{"Content-Type":"application/json"})},body:body===undefined?undefined:JSON.stringify(body),cache:"no-store",credentials:"omit"});
 if(version!==epoch)throw Error("Dashboard locked");
 if(!r.ok){if(r.status===401||r.status===403)lock();const data=await r.json().catch(()=>({}));throw Error(data.message||"Request failed (HTTP "+r.status+")");}
 return r.json();
}
function controls(){for(const b of document.querySelectorAll("button"))b.disabled=busy&&b.id!=="lock";for(const [prefix,offset] of [["org",orgOffset],["act",actOffset],["key",keyOffset]]){$(prefix+"Prev").disabled=busy||offset===0;$(prefix+"Next").disabled=busy||!more[prefix];}}
async function run(fn){if(busy)return;busy=true;controls();try{await fn();}catch(e){status(e.message);}finally{busy=false;controls();}}
function entry(title,detail){const row=document.createElement("div");row.className="entry";const h=document.createElement("strong");h.textContent=title;const p=document.createElement("p");p.textContent=detail;row.append(h,p);return row;}
function action(row,label,fn){const b=document.createElement("button");b.className="secondary";b.textContent=label;b.onclick=()=>void run(fn);row.append(b);}
function empty(id,rows){$(id).replaceChildren();if(!rows.length)$(id).textContent="No records on this page.";}
async function overview(){
 const data=await request("/v1/admin/overview");
 $("metrics").replaceChildren();
 for(const [label,value] of [["Customers",data.users],["Pending activation",data.pending_activation],["Organizations",data.organizations],["Disabled organizations",data.disabled_organizations],["Active API keys",data.active_keys]]){
  const card=document.createElement("div");card.className="metric";const number=document.createElement("strong");number.textContent=String(value);card.append(number,document.createTextNode(label));$("metrics").append(card);
 }
 const h=data.health;
 $("services").textContent="TTS: "+(h.tts_configured?"Configured":"Not configured")+" · STT: "+(h.stt_configured?"Configured":"Not configured")+" · LLM: "+(h.llm_configured?"Configured":"Not configured")+" · Free session slots: "+h.available_session_slots+" · Free inference slots: "+h.available_inference_slots;
 const results=await Promise.allSettled([request("/v1/metrics/latency"),request("/v1/metrics/resources")]);
 if(credential)$("runtime").textContent=JSON.stringify(results.map(r=>r.status==="fulfilled"?r.value:"Unavailable"),null,2);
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
  const row=entry(key.label,(key.revoked_at?"Revoked":expired?"Expired":"Active")+" · Expires "+(key.expires_at?new Date(key.expires_at*1000).toLocaleString():"Never"));
  if(!key.revoked_at)action(row,"Revoke key",async()=>{if(!confirm("Revoke this API key?"))return;const result=await request("/v1/admin/keys/revoke",{organization_id:selected.id,key_id:key.id});if(!result.changed)throw Error("Key already revoked or missing.");await keys();await overview();status("API key revoked.");});
  $("keys").append(row);
 }
}
async function refresh(){await overview();await activations();await organizations();if(selected)await keys();}
$("unlock").onsubmit=e=>{e.preventDefault();void run(async()=>{credential=$("credential").value.trim();$("credential").value="";try{await refresh();$("login").hidden=true;$("workspace").hidden=false;$("lock").hidden=false;status("Operator dashboard unlocked for this tab.");}catch(e){lock();throw e;}});};
$("lock").onclick=lock;$("refresh").onclick=()=>void run(refresh);$("dismiss").onclick=clearCode;$("closeKeys").onclick=()=>{selected=null;$("keys").replaceChildren();$("keyPanel").hidden=true;};
$("copy").onclick=async()=>{try{await navigator.clipboard.writeText($("code").value);status("Activation code copied.");}catch{status("Select and copy the activation code manually.");}};
for(const [prefix,get,set,load] of [["org",()=>orgOffset,v=>orgOffset=v,organizations],["act",()=>actOffset,v=>actOffset=v,activations],["key",()=>keyOffset,v=>keyOffset=v,keys]]){
 $(prefix+"Prev").onclick=()=>void run(async()=>{set(Math.max(0,get()-100));await load();});
 $(prefix+"Next").onclick=()=>void run(async()=>{if(more[prefix]){set(get()+100);await load();}});
}
window.addEventListener("pagehide",lock);
controls();
