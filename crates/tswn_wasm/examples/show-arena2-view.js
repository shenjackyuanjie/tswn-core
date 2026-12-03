/** 2.0快照适配原版展示DTO，战斗规则仍由独立引擎处理。 */
export function arena2States(snapshot) {
  return snapshot.members.map(({team_index,character:c,owner_id,minion_kind},id)=>({
    id,team_index,input_team_index:team_index,display_index:id,owner_id:owner_id??null,minion_kind:minion_kind??null,
    id_name:c.name,display_name:c.weapon?c.raw.split('+')[0]:c.name,_raw_display_name:c.raw,weapon_name:c.weapon?.name??null,
    icon_class_id:1000000+arena2RootOwner(snapshot,id),player_type:'Normal',hp:c.hp,max_hp:c.attrs[8],alive:c.hp>0,
    attack:c.attrs[0],defense:c.attrs[1],speed:c.attrs[2]+160,agility:c.attrs[3],magic:c.attrs[4],resistance:c.attrs[5],wisdom:c.attrs[6],momentum:c.momentum,
    resource_mode:'none',weapon_delta:c.weapon?.attr_delta??null,
    shield:c.positive.shield,max_shield:c.positive.shield,frozen:c.frozen_turns>0,
    status_labels:[...(c.frozen_turns?['冰冻 '+c.frozen_turns]:[]),...(c.positive.iron?['铁壁']:[]),...(c.positive.haste_turns?['加速 '+c.positive.haste_turns]:[]),...(c.positive.charge?['蓄力']:[]),...(c.positive.accumulate?['聚气']:[]),...(c.positive.trap_actions?[(c.positive.trap_damage_multiplier===3?'蓄力陷阱':'陷阱')+'（'+c.positive.trap_actions+'行动内）']:[]),...(c.positive.enraged||c.positive.rage_active?['愤怒']:[]),...(c.assault_heals?.length?['强袭回血（'+Math.max(...c.assault_heals.map(h=>h.remaining))+'回合）']:[]),...(c.pending_backstab!=null?['潜行']:[]),...arena2NegativeLabels(c.negative)],
  }));
}
/** 召唤单位沿归属链共用本体徽章，原版图标表不需要重建。 */
function arena2RootOwner(snapshot,id){
  for(let depth=0;depth<snapshot.members.length;depth++){
    const owner=snapshot.members[id]?.owner_id;if(owner==null||owner===id)return id;id=owner;
  }return id;
}
function arena2NegativeLabels(n){
  if(!n)return [];
  return [[n.poison_turns,'中毒'],[n.berserk_turns,'狂暴'],[n.charm_turns,'魅惑'],[n.slow_turns,'迟缓'],[n.burn_turns,'魔力降低'],[n.curse_chance,'诅咒'],[n.rend_stacks,'撕裂 '+n.rend_stacks]].filter(([value])=>value>0).map(([,label])=>label);
}
/** 天气说明同时用于独立日志行和顶部摘要，飓风显示本段已确定的类别。 */
export function arena2Weather(weather) {
  return ({
    sandstorm:{name:'沙尘暴',effect:'持续期间，普通攻击及目标为敌方的技能必定被回避。'},
    blizzard:{name:'暴雪',effect:'每次造成实际伤害后，仍存活的受伤者冰冻1回合。'},
    hurricane_physical:{name:'飓风',effect:'本次持续期间，所有物理伤害加倍。'},
    hurricane_spell:{name:'飓风',effect:'本次持续期间，所有法术伤害加倍。'},
    downpour:{name:'暴雨',effect:'持续期间，无法发动任何技能。'},
  })[weather]??{name:'晴天',effect:'无额外天气效果。'};
}
/** 按事件自身的角色位置拆分文本，名字中的数字和技能字样不会被误解析。 */
export function arena2Frame(frame, previous, catalog, weatherChanged=false) {
  const states=arena2States(frame.snapshot), working=previous.map(s=>({...s})), clips=[];
  const text=value=>({kind:'text',text:value});
  const clip=(parts,extra={})=>({parts,sidebar_states:states,sidebar_previous_states:previous,...extra});
  const rows=[];
  if(weatherChanged){
    const weather=arena2Weather(frame.weather);
    rows.push({clips:[clip([text("天气："),{kind:"highlight",text:weather.name},text("——"+weather.effect)])]});
  }
  frame.events.forEach((event,index)=>{
    const id=event.subject??(index===0||event.target==null?event.caster:event.target);
    const raw=frame.snapshot.members[id].character.raw;
    // 引擎事件以明确的主体开头，仅删除这个前缀，不全局替换名字。
    let rest=event.text.startsWith(raw)?event.text.slice(raw.length):event.text;
    const secondary=event.secondary_subject;
    if(secondary!=null){const raw=frame.snapshot.members[secondary].character.raw;if(rest.endsWith(raw))rest=rest.slice(0,-raw.length);}
    const before=event.hp_before??working[id]?.hp??states[id].hp, after=event.hp_after??(event.damage==null?before:Math.max(0,before-event.damage));
    working[id]={...states[id],hp:after};
    const parts=[{kind:'player',player_id:id,text:states[id].display_name,hp_before:before,hp_after:after,show_hp:event.damage!=null||before!==after,death_effect:rest==='被击倒了'}];
    if(event.damage!=null&&rest.startsWith('受到'+event.damage+'点')){
      parts.push(text('受到'),{kind:'data',text:String(event.damage)},text(rest.slice(('受到'+event.damage).length)));
    }else{
      const name=event.skill_text??catalog[event.skill??(index===0?frame.skill:null)]?.name;
      const position=name?rest.indexOf(name):-1;
      if(position>=0){parts.push(text(rest.slice(0,position)),{kind:'highlight',text:name},text(rest.slice(position+name.length)));}else parts.push(text(rest));
    }
    if(secondary!=null){parts.push({kind:'player',player_id:secondary,text:states[secondary].display_name,show_hp:false});}
    clips.push(clip(parts,{caster_ids:[event.caster],target_ids:event.target==null?[]:[event.target],tone:after>before?'recover':event.damage!=null?'damage':'normal'}));
  });
  if(clips.length)rows.push({clips});
  if(frame.done){
    const winners=states.filter(s=>s.team_index===frame.winner_team);
    const parts=frame.truncated?[text('已达到回合上限，未分胜负')]:winners.flatMap((s,i)=>[...(i?[text('、')]:[]),{kind:'player',player_id:s.id,text:s.display_name}]).concat(text(winners.length?'获胜！':'本局结束'));
    rows.push({clips:[clip(parts,{winner:true})]});
  }
  return {states,rows};
}
