/** 复用原版输入节点和播放按钮，2.0只拥有自己的战斗状态与日志。 */
export function createArena2Workspace({host,loadApi,input,inputPanel,inputStatus,start,pause,normal,fast,turbo,refresh}) {
  const status=host.querySelector("#arena2Status"), members=host.querySelector("#arena2Members"), log=host.querySelector("#arena2Log");
  const controls=[start,pause,normal,fast,turbo,refresh];
  let saved=null, input2=null, session=null,timer=null,token=0,visible=false,playing=false,speed="normal",catalog=[],lastWeather=null,lastRaw=null;
  function syncControls(){
    if(!visible)return;
    const done=!session||session.is_done();
    for(const b of [pause,normal,fast,turbo])b.disabled=done;
    refresh.disabled=!session;
    pause.classList.toggle("is-paused",!playing);
    pause.setAttribute("aria-label",playing?"暂停":"继续");
  }
  function message(text){status.textContent=text;if(visible)inputStatus.textContent=text;}
  function stopTimer(){if(timer!==null)clearTimeout(timer);timer=null;}
  function stop(){playing=false;stopTimer();syncControls();}
  function release(){stop();session?.free();session=null;}
  function row(text,weather=false) {
    const node=document.createElement("div");node.className="arena2-log-row"+(weather?" arena2-log-weather":"");node.textContent=text;log.append(node);
  }
  function render(snapshot) {
    const scroll=members.scrollTop;members.replaceChildren();
    let team=-1;
    for(const entry of snapshot.members) {
      const c=entry.character;
      if(entry.team_index!==team){team=entry.team_index;const title=document.createElement("strong");title.textContent="第"+(team+1)+"队";members.append(title);}
      const card=document.createElement("div");card.className="arena2-member"+(c.hp<=0?" is-dead":"");
      const title=document.createElement("strong");title.textContent=c.raw;card.append(title);
      const hp=document.createElement("div");hp.textContent="HP "+c.hp+"/"+c.attrs[8]+(c.frozen_turns?" · 冰冻"+c.frozen_turns+"回合":"");card.append(hp);
      const attrs=document.createElement("div");attrs.textContent=["攻","防","速","敏","魔","抗","智"].map((label,i)=>label+(c.attrs[i]+36)).join(" ")+" 势"+c.momentum;card.append(attrs);
      const skills=document.createElement("div");skills.className="arena2-skills";
      c.skills.levels.forEach((level,id)=>{
        if(!level||!catalog[id]?.name)return;
        const badge=document.createElement("span");badge.className="arena2-skill"+(catalog[id].implemented?"":" is-pending");
        badge.textContent=catalog[id].name+" "+level;
        if(!catalog[id].implemented)badge.title="此技能效果仍待迁移，当前不参与2.0对战";
        skills.append(badge);
      });
      card.append(skills);members.append(card);
    }
    members.scrollTop=scroll;
  }

  function pump(generation){
    if(!visible||!playing||!session||generation!==token)return;
    try {
      for(let i=0;i<(speed==="turbo"?20:speed==="fast"?4:1);i++){
        const frame=session.step();
        if(!frame){stop();syncControls();message("2.0战斗已结束。");return;}
        if(frame.weather!==lastWeather){lastWeather=frame.weather;row("第"+frame.round+"回合 · 天气："+({sandstorm:"沙尘暴",blizzard:"暴雪"}[frame.weather]??"晴天"),true);}
        frame.events.forEach(event=>row("第"+frame.round+"回合 · "+event.text));
        render(frame.snapshot);message("第"+frame.round+"回合 · "+({sandstorm:"沙尘暴",blizzard:"暴雪"}[frame.weather]??"晴天")+" · 无MP");
        if(frame.done){
          stop();syncControls();
          const result=frame.truncated?"已达到回合上限，未分胜负":frame.winner_team===null?"本局结束":"第"+(frame.winner_team+1)+"队获胜";
          message(result+" · 共"+frame.round+"回合");row(result,true);log.scrollTop=log.scrollHeight;return;
        }
      }
      log.scrollTop=log.scrollHeight;
      timer=setTimeout(()=>pump(generation),speed==="turbo"?0:speed==="fast"?40:160);
    }catch(error){stop();message(String(error?.message??error));}
  }
  async function begin(){
    const raw=input.value.trim();
    if(!raw){message("请输入至少两个名字。");input.focus();return;}
    if(raw.split(/\r?\n/)[0].trim()==="!test!"){message("2.0暂未开放评分，请直接输入参战名字。");return;}
    const generation=++token;release();start.disabled=true;message("正在准备2.0战斗…");
    try{
      const api=await loadApi();if(generation!==token||!visible)return;
      if(typeof api.Arena2Battle!=="function"||typeof api.Arena2Battle.prototype.step!=="function")throw new Error("请刷新页面以加载2.0引擎。");
      session=new api.Arena2Battle(raw,"",10000);catalog=api.arena2_skill_catalog();lastRaw=raw;
      render(session.snapshot());log.replaceChildren();lastWeather=null;
      row("2.0战斗开始 · 当前执行普攻、净化和舍身攻击；其他已登记技能效果仍待迁移。",true);
      inputPanel.hidden=true;playing=true;speed="normal";syncControls();pump(generation);
    }catch(error){release();inputPanel.hidden=false;message(String(error?.message??error));}
    finally{if(generation===token)start.disabled=false;}
  }
  return {
    enter(){
      saved={value:input.value,hidden:inputPanel.hidden,status:inputStatus.textContent,controls:controls.map(b=>[b,b.disabled,b.getAttribute("aria-label"),b.classList.contains("is-paused")])};
      visible=true;host.hidden=false;if(input2!==null)input.value=input2;inputPanel.hidden=false;syncControls();
      setTimeout(()=>{if(visible)input.focus();},0);
    },
    leave(){
      input2=input.value;token++;stop();visible=false;host.hidden=true;
      if(saved){input.value=saved.value;inputPanel.hidden=saved.hidden;inputStatus.textContent=saved.status;
        for(const [b,disabled,label,paused]of saved.controls){b.disabled=disabled;if(label===null)b.removeAttribute("aria-label");else b.setAttribute("aria-label",label);b.classList.toggle("is-paused",paused);}}
      saved=null;
    },
    edit(){stop();inputPanel.hidden=false;setTimeout(()=>input.focus(),0);},
    closeInput(){inputPanel.hidden=true;},
    togglePause(){if(playing)stop();else if(session&&!session.is_done()){playing=true;syncControls();pump(token);}},
    setSpeed(value){speed=value;stopTimer();if(session&&!session.is_done()){playing=true;syncControls();pump(token);}},
    restart(){if(lastRaw){input.value=lastRaw;void begin();}else this.edit();},
    dispose(){token++;visible=false;release();},
    start:begin,
  };
}
