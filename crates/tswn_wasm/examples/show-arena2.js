/** 2.0工作区独立于原版回放；切换只隐藏旧节点，不销毁状态或监听。 */
export function setupArena2Switch({ app, toggle, sidebar, onEnter = () => {}, onLeave = () => {} }) {
  let saved = null;
  function setActive(active) {
    if (active === Boolean(saved)) return;
    toggle.setAttribute("aria-checked", String(active));
    if (active) {
      saved = {
        parent: sidebar.parentNode,
        next: sidebar.nextSibling,
        collapsed: app.classList.contains("settings-collapsed"),
        inert: [...app.querySelectorAll(".battle-stage > .plist,.battle-stage > .pbody > .pbody-shell,.side-controls")]
          .map(element => [element, element.inert]),
        disabled: [...app.querySelectorAll("#rightControls button:not(#inputBtn):not(#pauseBtn):not(#normalBtn):not(#fastBtn):not(#turboBtn):not(#refreshBtn):not(#toggleControlsBtn),#rightControls input,#toggleSettingsBtn")]
          .map(element => [element, element.disabled]),
      };
      onEnter();
      // 手机端设置栏可能被移入输入面板，先移回主布局以保留退出开关。
      app.append(sidebar);
      app.classList.remove("settings-collapsed");
      document.documentElement.classList.add("arena2-active");
      for (const [element] of saved.inert) element.inert = true;
      for (const [element] of saved.disabled) element.disabled = true;
    } else {
      const previous = saved;
      saved = null;
      document.documentElement.classList.remove("arena2-active");
      previous.parent.insertBefore(sidebar, previous.next?.parentNode === previous.parent ? previous.next : null);
      app.classList.toggle("settings-collapsed", previous.collapsed);
      for (const [element, inert] of previous.inert) element.inert = inert;
      for (const [element, disabled] of previous.disabled) element.disabled = disabled;
      onLeave();
    }
    // switch只报告开关状态，不混用展开/折叠语义。
  }
  const change = () => setActive(!Boolean(saved));
  toggle.addEventListener("click", change);
  return { get active() { return Boolean(saved); }, setActive };
}
