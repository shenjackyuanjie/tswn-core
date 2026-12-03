import { renderPlayers, statsPanelHtml, buildFrameRows } from "./show-render.js?v=20261203-weather-sp";
import { buildIconClassCss } from "./show-utils.js?v=20261119-id-prefix";
import { buildPlayerDetailHtml } from "./show-detail.js?v=20261203-weather-sp";
import { arena2States, arena2Frame, arena2Weather } from "./show-arena2-view.js?v=20261203-weather-sp";

/** 复用原版输入、状态表和结构化日志，2.0只拥有独立战斗状态。 */
export function createArena2Workspace({host,loadApi,input,inputPanel,inputStatus,start,pause,normal,fast,turbo,refresh}) {
  const status=host.querySelector("#arena2Status"), members=host.querySelector("#arena2Members"), log=host.querySelector("#arena2Log");
  const stats=host.querySelector("#arena2Stats"), meta=host.querySelector("#arena2Meta");
  const iconStyle=host.querySelector("#arena2Icons");
  const detail=host.querySelector("#arena2Detail"), detailContent=host.querySelector("#arena2DetailContent");
  host.querySelector("#arena2CloseDetail").addEventListener("click",()=>{detail.hidden=true;});
  members.addEventListener("click",event=>{
    const button=event.target.closest("[data-player-detail-id]");if(!button)return;
    const state=states[Number(button.dataset.playerDetailId)];if(!state)return;
    stop();detailContent.innerHTML=buildPlayerDetailHtml(state,state,false);detail.hidden=false;
  });
  let states=[],players=[],playersById=new Map();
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
  function render(snapshot,previous=states) {
    states=arena2States(snapshot);
    renderPlayers(players,states,previous.length?previous:states,null,members,playersById,{showMp:false,showSp:false});
    stats.innerHTML=statsPanelHtml(states);stats.hidden=!states.length;
  }
  function appendFrame(frame){
    const view=arena2Frame(frame,states,catalog,frame.weather!==lastWeather);
    for(const chunk of buildFrameRows(view,frame.round,states,playersById)){
      const target=chunk.target==='battleRows'?log:chunk.target==='frameBody'?log.lastElementChild?.querySelector('.frame-body'):log.lastElementChild?.querySelector('.frame-body')?.lastElementChild;
      target?.insertAdjacentHTML('beforeend',chunk.html);
    }
    lastWeather=frame.weather;render(frame.snapshot);
  }

  function pump(generation){
    if(!visible||!playing||!session||generation!==token)return;
    try {
      for(let i=0;i<(speed==="turbo"?20:speed==="fast"?4:1);i++){
        const frame=session.step();
        if(!frame){stop();syncControls();message("2.0战斗已结束。");return;}
        appendFrame(frame);message("第"+frame.round+"回合 · "+arena2Weather(frame.weather).name+" · 无MP/SP");
        if(frame.done){
          stop();syncControls();
          const result=frame.truncated?"已达到回合上限，未分胜负":frame.winner_team===null?"本局结束":"第"+(frame.winner_team+1)+"队获胜";
          message(result+" · 共"+frame.round+"回合");log.scrollTop=log.scrollHeight;return;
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
      const snapshot=session.snapshot();
      players=arena2States(snapshot).map((state,id)=>({...state,icon_png_base64:api.arena2_name_icon(snapshot.members[id].character.raw)}));
      playersById=new Map(players.map(player=>[player.id,player]));iconStyle.textContent=buildIconClassCss(players);
      states=[];members.replaceChildren();delete members.dataset.playerLayoutKey;
      members.dataset.seedLine=raw.split(/\r?\n/).find(line=>line.startsWith("seed:"))?.slice(5)??"";
      render(snapshot);log.replaceChildren();lastWeather=undefined;detail.hidden=true;
      meta.textContent="当前执行普攻、净化和舍身攻击；其他已登记技能效果仍待迁移。";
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
