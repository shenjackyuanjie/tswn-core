import test from "node:test";
import assert from "node:assert/strict";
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
  const toggle={checked:false,addEventListener:(k,fn)=>events[k]=fn,setAttribute(){}};
  let entered=0,left=0;
  const controller=setupArena2Switch({app,toggle,sidebar,onEnter(){entered++},onLeave(){left++}});
  return {controller,pageRoot,parent,sidebar,content,alreadyInert,button,alreadyDisabled,toggle,events,app,
    counters:()=>[entered,left]};
}
test("2.0 hides the legacy work surface without destroying it and restores exact control states",()=>{
  const f=fixture();
  f.toggle.checked=true;f.events.change();
  assert.equal(f.controller.active,true);
  assert.equal(f.pageRoot.classList.contains("arena2-active"),true);
  assert.equal(f.sidebar.parentNode,f.app);
  assert.equal(f.content.inert,true);assert.equal(f.button.disabled,true);
  f.toggle.checked=false;f.events.change();
  assert.equal(f.sidebar.parentNode,f.parent);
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
