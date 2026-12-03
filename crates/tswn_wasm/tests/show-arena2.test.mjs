import test from "node:test";
import assert from "node:assert/strict";
import { createArena2Workspace } from "../examples/show-arena2-play.js";
import { setupArena2Switch } from "../examples/show-arena2.js";

// 直接验证切换所修改的可访问性、控件和节点归属，不按源码字符串锁定写法。
function classes(initial=[]) {
  const values=new Set(initial);
  return {add:k=>values.add(k),remove:k=>values.delete(k),contains:k=>values.has(k),
    toggle(k,on){if(on)values.add(k);else values.delete(k);}};
}
function fixture() {
  const pageRoot={classList:classes()};
  globalThis.document={documentElement:pageRoot};
  const savedNext={};
  const parent={insertBefore(node,next){assert.equal(next,savedNext);node.parentNode=this;}};
  savedNext.parentNode=parent;
  const sidebar={parentNode:parent,nextSibling:savedNext};
  const content={inert:false},alreadyInert={inert:true};
  const button={disabled:false},alreadyDisabled={disabled:true};
  const app={classList:classes(["settings-collapsed"]),append(node){node.parentNode=this;},
    querySelectorAll(selector){return selector.includes("#rightControls")?[button,alreadyDisabled]:[content,alreadyInert];}};
  const events={};
  const attributes={"aria-checked":"false"};
  const toggle={addEventListener:(k,fn)=>events[k]=fn,setAttribute(k,v){attributes[k]=v;}};
  let entered=0,left=0;
  const controller=setupArena2Switch({app,toggle,sidebar,onEnter(){entered++},onLeave(){left++}});
  return {controller,pageRoot,parent,sidebar,content,alreadyInert,button,alreadyDisabled,toggle,events,app,attributes,
    counters:()=>[entered,left]};
}
test("2.0 hides the legacy work surface without destroying it and restores exact control states",()=>{
  const f=fixture();
  f.events.click();
  assert.equal(f.controller.active,true);
  assert.equal(f.attributes["aria-checked"],"true");
  assert.equal(f.pageRoot.classList.contains("arena2-active"),true);
  assert.equal(f.sidebar.parentNode,f.app);
  assert.equal(f.content.inert,true);assert.equal(f.button.disabled,true);
  f.events.click();
  assert.equal(f.sidebar.parentNode,f.parent);
  assert.equal(f.attributes["aria-checked"],"false");
  assert.equal(f.content.inert,false);assert.equal(f.button.disabled,false);
  assert.equal(f.alreadyInert.inert,true);assert.equal(f.alreadyDisabled.disabled,true);
  assert.equal(f.app.classList.contains("settings-collapsed"),true);
  assert.deepEqual(f.counters(),[1,1]);
});
test("repeated requested mode does not overwrite the restoration snapshot",()=>{
  const f=fixture();
  f.controller.setActive(true);f.controller.setActive(true);
  f.controller.setActive(false);f.controller.setActive(false);
  assert.equal(f.controller.active,false);
  assert.deepEqual(f.counters(),[1,1]);
  assert.equal(f.button.disabled,false);
});

test("2.0 reuses the actual legacy input panel and restores its value and visibility",()=>{
  const input={value:"legacy-name",focus(){}}, inputPanel={hidden:true}, inputStatus={textContent:"legacy-status"};
  const button=()=>({disabled:false,classList:classes(),getAttribute(){return null;},setAttribute(){},removeAttribute(){}});
  // 展示层新增图标样式和详情入口，切换测试仍只验证实际状态恢复。
  const node=()=>({addEventListener(){}});
  const nodes={"#arena2Status":{},"#arena2Members":node(),"#arena2Log":{},"#arena2Icons":{},"#arena2CloseDetail":node()};
  const host={hidden:true,querySelector:key=>nodes[key]};
  const shared={input,inputPanel,inputStatus,start:button(),pause:button(),normal:button(),fast:button(),turbo:button(),refresh:button()};
  const workspace=createArena2Workspace({host,loadApi:async()=>({}),...shared});
  workspace.enter();
  assert.equal(inputPanel.hidden,false);
  assert.equal(input.value,"legacy-name");
  input.value="2.0-name";
  workspace.leave();
  assert.equal(input.value,"legacy-name");
  assert.equal(inputPanel.hidden,true);
  assert.equal(inputStatus.textContent,"legacy-status");
  workspace.enter();assert.equal(input.value,"2.0-name");
  workspace.leave();workspace.dispose();
});
