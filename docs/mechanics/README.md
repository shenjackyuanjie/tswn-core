# 战斗机制分析

[返回文档中心](../README.md)

- [Squall 科研 Boss](squall.md)：固定属性、重制科研技能、出勤流程、日志与反制。
- [RC Boss](rc-boss.md)：`rc@!` 抽卡/648 召唤、小受伤反雷与观察成长。
- [故障 AI Boss](robot-boss.md)：`robot@!` 受操作日志触发的反应规则。
- [被子（quilt）Boss](quilt.md)：`quilt@!` 本体免直伤、猴区与鱼衍生物及伤害分摊。
- [曙光（smdd）Boss](smdd.md)：`smdd@!` 常驻做局被动与七技能轮转。
- [咦（yi）Boss](yi.md)：`咦@!` 拜谢召唤与回蓝减半机制。
- [新纪元（xjy）Boss](xjy.md)：`新纪元@!` 猎豹补员与随机复合技能。
- [沙冰鱼（Shabby_fish）Boss](fish.md)：`Shabby_fish@!` 净化、魔高与全敌普攻。
- [TigerStar（豹星）Boss](tiger.md)：`TigerStar@!` 猎豹自爆、魅惑与红温。
- [暂时隐藏 Boss 规格](hidden-bosses.md)：下拉隐藏但保留输入/代码实现的自定义 Boss 参数参考。
- [Huaji 磁场 Boss](huaji-bosses.md)：海虎、黑暗、地狱、亚飞Ⅲ（`boss/magnetic/`）。
- [Rosmontic 自定义 Boss 清单](rosmontic-bosses.md)：30 名参考角色实现范围、`fox@!` / `ribbit@!` 小队与 [琪露诺](rosmontic-cirno.md)。
- [会员制餐厅 Boss](../boss-restaurant.md)：`会员制餐厅@!` 烹饪/喂菜、122 种方法与 `tswn_skill_capture` 同源重放。
- [涵虚（ReturnVoid）Boss](../boss-returnvoid.md)：`ReturnVoid@!` 七主动技能、两被动与护符翻面机制。
- [分身机制](clone.md)：本体与分身、衰减下限、SlotBoost 和 DIY 拟合。
- [技能衰减](skill-decay.md)：五种主动技能的衰减方式。
- [name_factor 与 rq](name-factor-rq.md)：实际对打和胜率评估的差异。
- [判胜语义](winner.md)：胜者定义、`alive_group_count` 的边界、Rust 与 legacy `md5.js` 的对照证据。

这些文档按当前 Runtime 源码说明机制，历史样本与 legacy 对照会单独标注；当前调用方式见 [公共 API](../reference/public-api.md)。JS 构造序号的历史机制和定位经验集中在 [why_ns 复盘](../archive/why-ns-review.md)。
