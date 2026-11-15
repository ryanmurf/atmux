import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const { namespaces,filterPods,cpu,memory,age,finished }=createRequire(import.meta.url)("./kubernetes.js");
test("namespace totals and issue-first ordering include completed pods",()=>{
  const pods=[{uid:"1",namespace:"apps",name:"good",healthy:true,restarts:0},{uid:"2",namespace:"system",name:"bad",healthy:false,restarts:4},{uid:"3",namespace:"apps",name:"done",healthy:true,restarts:0}];
  assert.deepEqual(namespaces(pods),[{name:"system",total:1,healthy:0,issues:1},{name:"apps",total:2,healthy:2,issues:0}]);
  assert.equal(filterPods(pods)[0].name,"bad");assert.equal(filterPods(pods,"apps").length,2);assert.equal(filterPods(pods,"","BAD",true).length,1);assert.equal(filterPods(pods,"apps","",true).length,0);
});
test("missing quantities remain distinct from zero and ages are bounded",()=>{
  assert.equal(cpu(null),"—");assert.equal(cpu(0),"0.0m");assert.equal(cpu(250),"250m");assert.equal(memory(undefined),"—");assert.equal(memory(1024**3),"1.0 GiB");
  assert.equal(age("invalid"),"—");assert.equal(age("2026-11-15T10:00:00Z",Date.parse("2026-11-15T10:05:00Z")),"5m");
});
test("finished pod failures are separate from current workload health",()=>{
  assert.equal(finished({phase:"Failed",status:"NodeShutdown"}),true);
  assert.equal(finished({phase:"Succeeded",status:"Completed"}),true);
  assert.equal(finished({phase:"Running",status:"CrashLoopBackOff"}),false);
  assert.equal(finished({phase:"Pending"}),false);
});
