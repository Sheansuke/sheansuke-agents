// Run: node --experimental-strip-types --test modules/notifications/ui/prefs.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {NATIVE_SOUNDS,TONES,defaultPrefs,desktopOs,parsePrefs,soundKindForEvent,soundToPlay,enabledEventNames,NOTIFICATION_EVENTS} from "./prefs.ts";

test("with nothing saved, the desktop app has notifications and sound on and the browser has them off",()=>{
  for(const raw of [null,undefined,"","not json","null","7"]){
    const desktop=parsePrefs(raw as any,true),web=parsePrefs(raw as any,false);
    assert.equal(desktop.enabled,true);assert.equal(desktop.sound,true);assert.equal(desktop.tab,true);
    for(const event of NOTIFICATION_EVENTS)assert.equal(desktop.events[event],true,event);
    assert.equal(web.enabled,false);assert.equal(web.sound,true);
  }
  assert.deepEqual(defaultPrefs(true).events,defaultPrefs(false).events);
});

test("a saved choice is never overridden by the new defaults",()=>{
  const off=JSON.stringify({enabled:false,events:{reply:false},excerpt:false,tab:false,sound:false});
  const prefs=parsePrefs(off,true);
  assert.equal(prefs.enabled,false);assert.equal(prefs.sound,false);assert.equal(prefs.excerpt,false);assert.equal(prefs.tab,false);
  assert.equal(prefs.events.reply,false);assert.equal(prefs.events.flowDone,true);
  // Notifications saved as on stay on in the browser too.
  assert.equal(parsePrefs(JSON.stringify({enabled:true}),false).enabled,true);
});

test("a preference saved before the sound existed gets the sound on, but keeps its switch as saved",()=>{
  const old=JSON.stringify({enabled:true,events:{reply:true,flowDone:true,flowFailed:true,approval:true},excerpt:true,tab:false});
  const prefs=parsePrefs(old,true);
  assert.equal(prefs.sound,true);assert.equal(prefs.tab,false);
  assert.equal(parsePrefs(JSON.stringify({enabled:false}),true).enabled,false);
});

test("only the end of a flow, a failure and an approval make a sound",()=>{
  assert.equal(soundKindForEvent("flowDone"),"done");
  assert.equal(soundKindForEvent("flowFailed"),"failed");
  assert.equal(soundKindForEvent("approval"),"approval");
  assert.equal(soundKindForEvent("reply"),null);
  assert.equal(soundKindForEvent("inbound"),null);
});

test("the sound needs notifications on, the sound switch on and that kind of notice on",()=>{
  const on=defaultPrefs(true);
  assert.equal(soundToPlay(on,"flowDone"),"done");
  assert.equal(soundToPlay(on,"reply"),null);
  assert.equal(soundToPlay({...on,sound:false},"flowFailed"),null);
  assert.equal(soundToPlay({...on,enabled:false},"approval"),null);
  assert.equal(soundToPlay({...on,events:{...on.events,approval:false}},"approval"),null);
});

test("each kind has its own system sound per OS and its own browser tone",()=>{
  for(const os of ["windows","macos","linux"] as const){
    const names=Object.values(NATIVE_SOUNDS[os]);
    assert.equal(new Set(names).size,3,os);
  }
  const signatures=Object.values(TONES).map(t=>JSON.stringify(t));
  assert.equal(new Set(signatures).size,3);
  assert.equal(desktopOs("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),"windows");
  assert.equal(desktopOs("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)"),"macos");
  assert.equal(desktopOs("Mozilla/5.0 (X11; Linux x86_64)"),"linux");
});

test("the engine is told exactly the kinds the user left on, so its toasts follow the same switches",()=>{
  assert.deepEqual(enabledEventNames(defaultPrefs(true)),NOTIFICATION_EVENTS);
  const some=parsePrefs(JSON.stringify({enabled:true,events:{reply:false,inbound:false}}),true);
  assert.deepEqual(enabledEventNames(some),["flowDone","flowFailed","approval"]);
  const none=parsePrefs(JSON.stringify({enabled:true,events:{reply:false,flowDone:false,flowFailed:false,approval:false,inbound:false}}),true);
  assert.deepEqual(enabledEventNames(none),[]);
});
