// 从指定版本的 Huaji 参考源码导出初始化配置和原始图标，不执行页面入口。
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm'),crypto=require('node:crypto'),cp=require('node:child_process');
const [input,python='python']=process.argv.slice(2);
if(!input)throw Error('用法：node scripts/huaji/extract-reference.cjs MD5_JS [PYTHON]');
const bytes=fs.readFileSync(input),sha256=crypto.createHash('sha256').update(bytes).digest('hex');
if(sha256!=='808719d1ebde0a5d694cd43913cbd7882bb6a67984beaee58da816f2a3e1f02a')throw Error('参考源码版本不符，请先核对原站机制再更新摘要');
const source=bytes.toString('utf8');
const marker='console.log($.md)';
if(source.split(marker).length!==2)throw Error('源码导出锚点必须唯一');
const names=['dark','hell','ironbird','tigershark'];
const root=path.resolve(__dirname,'../..'),icons=path.join(root,'assets/huaji-boss-icons');
fs.mkdirSync(icons,{recursive:true});
const bosses=names.map(name=>{
    // 每个角色独立初始化，避免参考运行时的全局编号串扰。
    const context={console:{log(){}},dartMainRunner(){},setTimeout,clearTimeout};
    vm.runInNewContext(source.replace(marker,'globalThis.ref={T,$}'),context,{timeout:10000});
    const p=context.ref.T.hd(name,'!',null,null);p.av();
    const gif=source.match(new RegExp('"'+name+'",\\s*"(R0lG[^"\\n]+)"'));
    if(!gif)throw Error(name+' 缺少原始图标');
    fs.writeFileSync(path.join(icons,name+'.gif'),Buffer.from(gif[1],'base64'));
    return {name,raw:name+'@!',attrs:Array.from(p.u),runtime:{attack:p.Q,defense:p.ch,speed:p.cx,agility:p.cy,magic:p.db,resistance:p.dx,wisdom:p.dy,hp:p.fr,mp:p.fy},order:p.k1.map(s=>p.id.indexOf(s)),skills:p.id.map((s,slot)=>({slot,class:s.constructor.name,level:s.f}))};
});
const table={source:'https://huajiww.github.io/namerena/md5.js',source_sha256:sha256,bosses};
fs.writeFileSync(path.join(root,'docs/mechanics/huaji-boss-table.json'),JSON.stringify(table,null,2)+'\n','utf8');
// GIF 仅在维护时解码；核心及 WASM 直接使用固定 RGBA，运行时无需解码器。
cp.execFileSync(python,['-c','import sys,pathlib; from PIL import Image; p=pathlib.Path(sys.argv[1]); names=["dark","hell","ironbird","tigershark"]; images=[Image.open(p/(n+".gif")).convert("RGBA") for n in names]; assert all(i.size==(16,16) for i in images); pathlib.Path(sys.argv[2]).write_bytes(b"".join(i.tobytes() for i in images))',icons,path.join(root,'crates/tswn_core/src/namerena/icon_render/huaji_rgba.bin')]);
console.log('已导出四个 Boss 的初始化配置与自定义图标');
