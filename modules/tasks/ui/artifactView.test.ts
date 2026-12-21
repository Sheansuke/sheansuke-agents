import assert from "node:assert/strict";
import {test} from "node:test";
import {artifactProblem,base64Of,dimensions,formatBytes,linkable,localProblem,MAX_ARTIFACT_BYTES,orderArtifacts} from "./artifactView.ts";
import type {TaskArtifact} from "./types.ts";

const art=(id:string,validity:"unknown"|"stale",removed=false):TaskArtifact=>({id,verified:{sha256:id,bytes:10,width:4,height:3,format:"png",mime:"image/png",addedAt:"2026-01-01 00:00:00",origin:"manualUpload",step:null},declared:{name:id},sourcePath:null,linkedAt:null,removed,validity,staleReason:validity==="stale"?"retried":null});

test("engine errors become a problem the screen can word, and an unknown one is generic",()=>{
  assert.equal(artifactProblem(new Error("artifact.unsupportedFormat")),"unsupportedFormat");
  assert.equal(artifactProblem(new Error("artifact.tooLarge")),"tooLarge");
  assert.equal(artifactProblem("artifact.imageTooBig"),"imageTooBig");
  assert.equal(artifactProblem(new Error("acceptance.evidenceChanged")),"evidenceChanged");
  assert.equal(artifactProblem(new Error("acceptance.unknownCriterion")),"unknownCriterion");
  assert.equal(artifactProblem(new Error("boom")),"failed");
});
test("a chosen file is checked before it is read",()=>{
  assert.equal(localProblem({size:0,type:"image/png"}),"empty");
  assert.equal(localProblem({size:MAX_ARTIFACT_BYTES+1,type:"image/png"}),"tooLarge");
  assert.equal(localProblem({size:10,type:"image/svg+xml"}),"unsupportedFormat");
  assert.equal(localProblem({size:10,type:"application/pdf"}),"unsupportedFormat");
  for(const type of ["image/png","image/jpeg","image/webp","image/gif"])assert.equal(localProblem({size:10,type}),null);
});
test("base64 and sizes",()=>{
  assert.equal(base64Of("data:image/png;base64,QUJD"),"QUJD");
  assert.equal(base64Of("nothing"),"");
  assert.deepEqual([formatBytes(900),formatBytes(2048),formatBytes(300*1024),formatBytes(3*1024*1024)],["900 B","2.0 KB","300 KB","3.0 MB"]);
  assert.equal(dimensions({width:1280,height:720}),"1280×720");
});
test("stale images go after the current ones and removed ones are not offered for linking",()=>{
  assert.deepEqual(orderArtifacts([art("a","stale"),art("b","unknown"),art("c","unknown")]).map(a=>a.id),["b","c","a"]);
  assert.deepEqual(linkable([art("a","unknown"),art("b","unknown",true)]).map(a=>a.id),["a"]);
});
