//! 2.0 独立随机流，只保留名字构建与标准攻击需要的兼容算法。
#[derive(Debug, Clone)]
pub struct Random {
    pub state: [u8; 256],
    i: u8,
    j: u8,
}
impl Random {
    /// 完整混入任意长度材料，避免超过256字节时只有前缀参与KSA。
    pub fn from_material(domain: &[u8], material: &[u8]) -> Self {
        let mut rng = Self::new(domain);
        for chunk in material.chunks(128) {
            rng.update(chunk, 2);
        }
        rng
    }
    pub fn new(key: &[u8]) -> Self {
        let mut rng = Self {
            state: std::array::from_fn(|i| i as u8),
            i: 0,
            j: 0,
        };
        rng.update(key, 1);
        rng
    }
    /// KSA 更新不重置 PRGA 游标，与原版名字构建的 update 一致。
    pub fn update(&mut self, key: &[u8], rounds: usize) {
        assert!(!key.is_empty());
        for _ in 0..rounds {
            let mut j = 0u8;
            for i in 0..256 {
                j = j.wrapping_add(self.state[i]).wrapping_add(key[i % key.len()]);
                self.state.swap(i, j as usize);
            }
        }
    }
    pub fn byte(&mut self) -> u8 {
        self.i = self.i.wrapping_add(1);
        self.j = self.j.wrapping_add(self.state[self.i as usize]);
        self.state.swap(self.i as usize, self.j as usize);
        self.state[self.state[self.i as usize].wrapping_add(self.state[self.j as usize]) as usize]
    }
    /// 70 项技能加五个空位仍小于 256，上界抽样保持原版的双字节消费。
    pub fn range(&mut self, upper: usize) -> usize {
        assert!((1..=255).contains(&upper));
        ((usize::from(self.byte()) << 8) | usize::from(self.byte())) % upper
    }
    /// 行动权重可超过255；拒绝抽样消除取模偏差，不改变技能的原有随机消费。
    pub fn range_wide(&mut self, upper: usize) -> usize {
        let bound = u32::try_from(upper).expect("抽样上界须在u32范围内");
        assert!(bound > 0);
        let limit = (1u64 << 32) / u64::from(bound) * u64::from(bound);
        loop {
            let value = u32::from_le_bytes(std::array::from_fn(|_| self.byte()));
            if u64::from(value) < limit {
                return (value % bound) as usize;
            }
        }
    }
    pub fn shuffle<T: Clone>(&mut self, items: &mut [T]) {
        let n = items.len();
        if n <= 1 {
            return;
        }
        let mut order: Vec<_> = (0..n).collect();
        let mut b = 0;
        for _ in 0..2 {
            for a in 0..n {
                b = (b + order[a] + self.range(n)) % n;
                order.swap(a, b);
            }
        }
        let old = items.to_vec();
        for (i, source) in order.into_iter().enumerate() {
            items[i] = old[source].clone();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rc4_standard_sequence() {
        let mut r = Random::new(b"Key");
        assert_eq!(
            std::array::from_fn::<_, 10, _>(|_| r.byte()),
            [0xeb, 0x9f, 0x77, 0x81, 0xb7, 0x34, 0xca, 0x72, 0xa7, 0x19]
        );
    }
}
