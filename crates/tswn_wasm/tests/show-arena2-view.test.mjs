import test from 'node:test';
import assert from 'node:assert/strict';
import { arena2States, arena2Frame, arena2Weather } from '../examples/show-arena2-view.js';
import { renderPlayers, statsPanelHtml, buildFrameRows } from '../examples/show-render.js';
import { buildPlayerDetailHtml } from '../examples/show-detail.js';

// 使用真实DTO形状验证适配结果和安全渲染，不锁定文件结构。
const member=(name,hp=100)=>({team_index:name==='robot'?1:0,character:{name,raw:name+'@!',hp,attrs:[1,2,3,4,5,6,7,200,100],momentum:200,frozen_turns:0,positive:{shield:0,iron:false,haste_turns:0,charge:false}}});
const snapshot={members:[member('受到15点<script>'),member('robot')]};
test('2.0复用原版表格，展示外显属性和势且不生成MP或SP',()=>{
 const states=arena2States(snapshot),players=new Map(states.map(s=>[s.id,s]));
 const list={dataset:{},querySelectorAll:()=>[],innerHTML:''};
 renderPlayers(states,states,states,null,list,players,{showMp:false,showSp:false});
 assert.doesNotMatch(list.innerHTML,/mpwrap|mp-val|move-val|undefined|NaN|蓝量|体力/);
assert.match(list.innerHTML,/&lt;script&gt;/);
 const stats=statsPanelHtml(states);assert.match(stats,/攻 37/);assert.match(stats,/速 39/);assert.match(stats,/势 200/);
 const detail=buildPlayerDetailHtml(states[0],states[0],false);assert.doesNotMatch(detail,/蓝量|体力|召唤物/);assert.match(detail,/势/);
});
test('2.0结构化事件保留角色身份、伤害血条及技能高亮，名字中的数字不会被拆开',()=>{
 const before=arena2States(snapshot),next={...snapshot,members:[snapshot.members[0],member('robot',85)]};
 const frame={round:1,weather:null,skill:17,done:false,snapshot:next,events:[
  {caster:0,target:1,text:snapshot.members[0].character.raw+'使用净化',damage:null},
  {caster:0,target:1,text:'robot@!受到15点法术伤害',damage:15},
 ]};
 const view=arena2Frame(frame,before,[...Array(17),{name:'净化'}],true);
 const hit=view.rows[1].clips[1].parts[0];assert.equal(hit.player_id,1);assert.equal(hit.hp_before,100);assert.equal(hit.hp_after,85);
 const html=buildFrameRows(view,1,before,new Map(before.map(s=>[s.id,s]))).map(c=>c.html).join('');
 assert.match(html,/round-block/);assert.match(html,/frame-chip/);assert.match(html,/actor-hp/);assert.match(html,/skill-token[^>]*>净化/);assert.match(html,/message-number[^>]*>15/);
 assert.doesNotMatch(html,/<script>/);assert.match(html,/受到15点&lt;script&gt;/);
});

test('天气独占一行，名称后显示该段的实际效果',()=>{
 for(const [kind,expected] of [['sandstorm','回避'],['blizzard','冰冻1回合'],['hurricane_physical','物理伤害加倍'],['hurricane_spell','法术伤害加倍'],['downpour','无法发动任何技能'],[null,'无额外天气效果']]){
  const frame={round:3,weather:kind,snapshot,events:[{caster:0,target:1,text:snapshot.members[0].character.raw+'发起攻击',damage:null}]};
  const view=arena2Frame(frame,arena2States(snapshot),[],true);
  assert.equal(view.rows.length,2);assert.equal(view.rows[0].clips.length,1);
  const weatherText=view.rows[0].clips[0].parts.map(p=>p.text).join('');
  assert.match(weatherText,new RegExp(expected));assert.equal(view.rows[1].clips[0].parts[0].kind,'player');
  assert.ok(weatherText.startsWith('天气：'+arena2Weather(kind).name+'——'));
 }
});

test('多段技能使用明确的事件主体与逐段HP，召唤物沿用本体头像',()=>{
 const child={...member('child'),owner_id:0,minion_kind:'clone'};
 const next={members:[member('受到15点<script>',97),member('robot',85),child]};
 const frame={round:2,skill:0,weather:null,snapshot:next,events:[
  {caster:1,target:0,subject:0,text:snapshot.members[0].character.raw+'受到3点法术伤害',damage:3,hp_before:100,hp_after:97},
  {caster:0,target:1,subject:0,skill:0,text:snapshot.members[0].character.raw+'使用火球术',damage:null},
  {caster:0,target:1,subject:1,text:'robot@!受到15点法术伤害',damage:15,hp_before:100,hp_after:85},
  {caster:0,target:2,subject:2,text:'child@!加入战斗',damage:null},
 ]};
 const view=arena2Frame(frame,arena2States(snapshot),[{name:'火球术'}]);
 assert.equal(view.rows[0].clips[1].parts[0].player_id,0);
 assert.equal(view.rows[0].clips[2].parts[0].hp_before,100);
 assert.equal(view.rows[0].clips[2].parts[0].hp_after,85);
 assert.equal(view.states[2].icon_class_id,view.states[0].icon_class_id);
 const html=buildFrameRows(view,2,arena2States(snapshot),new Map(view.states.map(s=>[s.id,s]))).map(c=>c.html).join('');
 assert.match(html,/skill-token[^>]*>火球术/);assert.match(html,/child/);assert.doesNotMatch(html,/<script>/);
});

test('顶栏显示装备后数字并将正负差值分为独立的小字节点',()=>{
 const state={...arena2States(snapshot)[0],attack:39,defense:14,weapon_delta:[25,-10,0,0,0,0,0,0,20]};
 const html=statsPanelHtml([state]);
 assert.match(html,/weapon-stat-value">75<\/span><span class="weapon-stat-delta is-positive"[^>]*>\+25/);
 assert.match(html,/weapon-stat-value">50<\/span><span class="weapon-stat-delta is-negative"[^>]*>-10/);
 assert.doesNotMatch(html,/>\+0</);assert.match(html,/HP 100\/<span class="weapon-stat-value">100/);
 const equipped=structuredClone(snapshot);equipped.members[0].character.weapon={attr_delta:state.weapon_delta};
 assert.deepEqual(arena2States(equipped)[0].weapon_delta,state.weapon_delta);
 assert.doesNotMatch(statsPanelHtml(arena2States(snapshot)),/weapon-stat-/);
});

test('规范武器名以独立蓝字后缀出现在顶栏、名单和日志中且安全转义',()=>{
 const equipped=structuredClone(snapshot);const c=equipped.members[0].character;
 c.name='1';c.raw='1@1+剑@1';c.weapon={name:'剑@1',attr_delta:Array(9).fill(0)};
 const states=arena2States(equipped),byId=new Map(states.map(s=>[s.id,s]));
 assert.equal(states[0].display_name,'1@1');assert.equal(states[0].weapon_name,'剑@1');
 const header=statsPanelHtml(states);assert.match(header,/1@1<span class="weapon-name">\+剑@1/);assert.doesNotMatch(header,/剑@2/);
 const list={dataset:{},querySelectorAll:()=>[],innerHTML:''};renderPlayers(states,states,states,null,list,byId,{showMp:false,showSp:false});
 assert.match(list.innerHTML,/#0 1@1<span class="weapon-name">\+剑@1/);
 const frame={round:1,weather:null,snapshot:equipped,skill:null,events:[{caster:0,target:1,subject:0,text:'1@1+剑@1发起攻击'}]};
 const html=buildFrameRows(arena2Frame(frame,states,[]),1,states,byId).map(c=>c.html).join('');assert.match(html,/#0 1@1<span class="weapon-name">\+剑@1/);
 states[0].weapon_name='<img src=x onerror=1>';assert.doesNotMatch(statsPanelHtml(states),/<img/);assert.match(statsPanelHtml(states),/&lt;img/);
});

test('新增技能自定义发动文本保留技能高亮和强袭的两个角色标记',()=>{
 const state=arena2States(snapshot),source=snapshot.members[0].character.raw,target=snapshot.members[1].character.raw;
 for(const [skill,suffix,highlight] of [[36,'布下陷阱','陷阱'],[36,'的陷阱生效','陷阱'],[37,'发动穿刺','穿刺'],[38,'投掷出炸弹','炸弹'],[39,'发动横斩','横斩'],[40,'被激怒','激怒'],[40,'进入愤怒状态','愤怒']]){
  const frame={round:1,weather:null,snapshot,events:[{caster:0,target:0,subject:0,skill,skill_text:highlight,text:source+suffix}]};
  const view=arena2Frame(frame,state,[]);const parts=view.rows[0].clips[0].parts;
  assert.equal(parts.find(p=>p.kind==='highlight').text,highlight);
  const html=buildFrameRows(view,1,state,new Map(state.map(s=>[s.id,s]))).map(c=>c.html).join('');assert.doesNotMatch(html,/<script>/);
 }
 const frame={round:1,weather:null,snapshot,events:[{caster:0,target:1,subject:0,secondary_subject:1,skill:41,skill_text:'强袭',text:source+'强袭'+target}]};
 const parts=arena2Frame(frame,state,[]).rows[0].clips[0].parts;
 assert.deepEqual(parts.filter(p=>p.kind==='player').map(p=>p.player_id),[0,1]);assert.equal(parts.find(p=>p.kind==='highlight').text,'强袭');
 assert.equal(parts.filter(p=>p.kind==='text').map(p=>p.text).join(''),'');
});
test('陷阱、撕裂、愤怒和强袭回血状态能从战斗快照显示',()=>{
 const data=structuredClone(snapshot);const c=data.members[0].character;
 c.positive.trap_actions=3;c.positive.trap_damage_multiplier=3;c.positive.enraged=true;c.negative={rend_stacks:2};c.assault_heals=[{amount:20,remaining:2}];
 const state=arena2States(data)[0];assert.ok(state.status_labels.includes('蓄力陷阱（3行动内）'));assert.ok(state.status_labels.includes('撕裂 2'));assert.ok(state.status_labels.includes('愤怒'));assert.ok(state.status_labels.includes('强袭回血（2回合）'));
});
