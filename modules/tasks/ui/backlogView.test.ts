import test from "node:test";
import assert from "node:assert/strict";
import {LIMITS,enqueueKey,imageDelivery,errorCode,formChanged,formIssues,moveTarget,needsPerson,requestBytes,splitByStatus,splitLines,stageTone} from "./backlogView.ts";
import type {Draft,QueueEntry} from "./backlogApi.ts";

const form=(over:Partial<{title:string;description:string;criteria:string;refs:string}>={})=>({title:"Add spawning",description:"",criteria:"",refs:"",...over});

test("lines are trimmed, blank ones dropped and repeats kept once",()=>{
  assert.deepEqual(splitLines("  one \r\n\r\ntwo\none\n"),["one","two"]);
  assert.deepEqual(splitLines(""),[]);
});

test("the form reports what the engine would refuse before anything is sent",()=>{
  assert.deepEqual(formIssues(form()),[]);
  assert.deepEqual(formIssues(form({title:"   "})),["titleEmpty"]);
  assert.ok(formIssues(form({title:"x".repeat(LIMITS.title+1)})).includes("titleLong"));
  assert.ok(formIssues(form({description:"y".repeat(LIMITS.description+1)})).includes("descriptionLong"));
  assert.ok(formIssues(form({criteria:Array.from({length:LIMITS.criteria+1},(_,n)=>`c${n}`).join("\n")})).includes("tooManyCriteria"));
  assert.ok(formIssues(form({criteria:"z".repeat(LIMITS.criterion+1)})).includes("criterionLong"));
  assert.ok(formIssues(form({refs:Array.from({length:LIMITS.refs+1},(_,n)=>`#f${n}`).join("\n")})).includes("tooManyRefs"));
});

test("the composed request is measured in bytes, like the engine does",()=>{
  assert.equal(requestBytes("Hi","",[]),new TextEncoder().encode("[queue 00000000] Hi").length);
  assert.equal(requestBytes("Hi","body",["a","b"]),new TextEncoder().encode("[queue 00000000] Hi\n\nbody\n\nAcceptance criteria:\n1. a\n2. b").length);
  // Accents and emoji weigh more than characters, so a draft can be within the character limits and still too long.
  const heavy=form({description:"é".repeat(LIMITS.description),criteria:Array.from({length:LIMITS.criteria},(_,n)=>"ñ".repeat(LIMITS.criterion-1)+n).join("\n")});
  assert.deepEqual(formIssues(heavy),["requestLong"]);
});

test("only a real change counts as an edit",()=>{
  assert.equal(formChanged(form(),form({title:"  Add spawning "})),false);
  assert.equal(formChanged(form({criteria:"a\n\nb"}),form({criteria:"a\nb"})),false);
  assert.equal(formChanged(form(),form({description:"now with details"})),true);
});

test("moving by one place stops at the ends",()=>{
  assert.equal(moveTarget(0,"up",3),null);
  assert.equal(moveTarget(1,"up",3),0);
  assert.equal(moveTarget(1,"down",3),2);
  assert.equal(moveTarget(2,"down",3),null);
});

test("states keep one tone each and the ones that need the person are warnings",()=>{
  assert.equal(stageTone("planDraft"),"warn");
  assert.equal(stageTone("needsAnswer"),"warn");
  assert.equal(stageTone("needsYou"),"warn");
  assert.equal(stageTone("failed"),"danger");
  assert.equal(stageTone("done"),"ok");
  assert.equal(stageTone("draft"),"neutral");
  const entry=(stage:QueueEntry["stage"])=>({stage}) as QueueEntry;
  assert.equal(needsPerson({paused:false,running:entry("running")}),false);
  assert.equal(needsPerson({paused:false,running:entry("planDraft")}),true);
  assert.equal(needsPerson({paused:false,running:entry("needsAnswer")}),true);
  assert.equal(needsPerson({paused:true,running:null}),true);
  assert.equal(needsPerson({paused:false,running:null}),false);
});

test("the enqueue key is stable for one draft revision and bounded",()=>{
  assert.equal(enqueueKey("abc",2),enqueueKey("abc",2));
  assert.notEqual(enqueueKey("abc",2),enqueueKey("abc",3));
  assert.ok(enqueueKey("x".repeat(200),1).length<=80);
});

test("engine error codes are found inside the transport's message",()=>{
  assert.equal(errorCode(Error("backlog.stale")),"backlog.stale");
  assert.equal(errorCode(Error("Error: queue.coordinatorOff (400)")),"queue.coordinatorOff");
  assert.equal(errorCode("artifact.tooLarge"),"artifact.tooLarge");
  assert.equal(errorCode(Error("network down")),"unknown");
});

test("finished drafts are kept apart from the ones still open",()=>{
  const d=(id:string,status:Draft["status"])=>({id,status}) as Draft;
  const {open,done}=splitByStatus([d("a","draft"),d("b","queued"),d("c","completed")]);
  assert.deepEqual([open.map(x=>x.id),done.map(x=>x.id)],[["a","b"],["c"]]);
});

test("only the first images reach the agents as images; the screen says how many and how many only as files",()=>{
  assert.deepEqual(imageDelivery(0),{asImages:0,asFiles:0});
  assert.deepEqual(imageDelivery(3),{asImages:3,asFiles:0});
  assert.deepEqual(imageDelivery(LIMITS.modelImages),{asImages:LIMITS.modelImages,asFiles:0});
  assert.deepEqual(imageDelivery(10),{asImages:4,asFiles:6});
});
