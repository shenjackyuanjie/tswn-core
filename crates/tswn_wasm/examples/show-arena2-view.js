/** 2.0快照适配原版展示DTO，战斗规则仍由独立引擎处理。 */
export function arena2States(snapshot) {
  return snapshot.members.map(({team_index,character:c},id)=>({
    id,team_index,input_team_index:team_index,display_index:id,owner_id:null,minion_kind:null,
    id_name:c.name,display_name:c.name,_raw_display_name:c.raw,
    icon_class_id:1000000+id,player_type:'Normal',hp:c.hp,max_hp:c.attrs[8],alive:c.hp>0,
    attack:c.attrs[0],defense:c.attrs[1],speed:c.attrs[2]+160,agility:c.attrs[3],magic:c.attrs[4],resistance:c.attrs[5],wisdom:c.attrs[6],momentum:c.momentum,
    resource_mode:'none',move_point:(snapshot.move_points?.[id]??0)*2,
    shield:c.positive.shield,max_shield:c.positive.shield,frozen:c.frozen_turns>0,
    status_labels:[...(c.frozen_turns?['冰冻 '+c.frozen_turns]:[]),...(c.positive.iron?['铁壁']:[]),...(c.positive.haste_turns?['加速 '+c.positive.haste_turns]:[]),...(c.positive.charge?['蓄力']:[])],
  }));
}
/** 按事件自身的角色位置拆分文本，名字中的数字和技能字样不会被误解析。 */
export function arena2Frame(frame, previous, catalog, weatherChanged=false) {
  const states=arena2States(frame.snapshot), working=previous.map(s=>({...s})), clips=[];
  const text=value=>({kind:'text',text:value});
  const clip=(parts,extra={})=>({parts,sidebar_states:states,sidebar_previous_states:previous,...extra});
  if(weatherChanged)clips.push(clip([text('天气：'),{kind:'highlight',text:({sandstorm:'沙尘暴',blizzard:'暴雪'}[frame.weather]??'晴天')}]));
  frame.events.forEach((event,index)=>{
    const id=index===0||event.target==null?event.caster:event.target;
    const raw=frame.snapshot.members[id].character.raw;
    // 引擎事件以明确的主体开头，仅删除这个前缀，不全局替换名字。
    let rest=event.text.startsWith(raw)?event.text.slice(raw.length):event.text;
    const before=working[id].hp, after=event.damage==null?before:Math.max(0,before-event.damage);
    working[id].hp=after;
    const parts=[{kind:'player',player_id:id,text:states[id].display_name,hp_before:before,hp_after:after,show_hp:event.damage!=null,death_effect:rest==='被击倒了'}];
    if(event.damage!=null&&rest.startsWith('受到'+event.damage+'点')){
      parts.push(text('受到'),{kind:'data',text:String(event.damage)},text(rest.slice(('受到'+event.damage).length)));
    }else if(index===0&&frame.skill!=null&&catalog[frame.skill]?.name&&rest.endsWith(catalog[frame.skill].name)){
      const name=catalog[frame.skill].name;parts.push(text(rest.slice(0,-name.length)),{kind:'highlight',text:name});
    }else parts.push(text(rest));
    clips.push(clip(parts,{caster_ids:[event.caster],target_ids:event.target==null?[]:[event.target],tone:event.damage!=null?'damage':'normal'}));
  });
  const rows=clips.length?[{clips}]:[];
  if(frame.done){
    const winners=states.filter(s=>s.team_index===frame.winner_team);
    const parts=frame.truncated?[text('已达到回合上限，未分胜负')]:winners.flatMap((s,i)=>[...(i?[text('、')]:[]),{kind:'player',player_id:s.id,text:s.display_name}]).concat(text(winners.length?'获胜！':'本局结束'));
    rows.push({clips:[clip(parts,{winner:true})]});
  }
  return {states,rows};
}
