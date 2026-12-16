use crate::msg::{Act, Rect};

pub struct Zones {
    slots: Vec<Vec<(Rect, Act)>>,
}

impl Zones {
    pub fn new() -> Self {
        Self { slots: Vec::new() }
    }

    pub fn clear_all(&mut self) {
        for slot in &mut self.slots {
            slot.clear();
        }
    }

    pub fn begin_slot(&mut self, slot: usize) {
        if slot >= self.slots.len() {
            self.slots.resize_with(slot + 1, Vec::new);
        }
        self.slots[slot].clear();
    }

    pub fn push(&mut self, slot: usize, rect: Rect, act: Act) {
        if slot >= self.slots.len() {
            self.slots.resize_with(slot + 1, Vec::new);
        }
        self.slots[slot].push((rect, act));
    }

    #[cfg(test)]
    pub fn hit(&self, p: (f64, f64)) -> Option<&Act> {
        self.hit_with_rect(p).map(|(_, act)| act)
    }

    pub fn hit_with_rect(&self, p: (f64, f64)) -> Option<(Rect, &Act)> {
        for slot in self.slots.iter().rev() {
            for (rect, act) in slot.iter().rev() {
                if rect.has(p) {
                    return Some((*rect, act));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_returns_last_pushed_and_preserves_capacity() {
        let mut z = Zones::new();
        z.begin_slot(0);
        z.push(0, Rect { x: 0, y: 0, w: 100, h: 32 }, Act::PopupToggle("cal"));
        z.push(0, Rect { x: 20, y: 0, w: 20, h: 32 }, Act::VolMute);
        z.begin_slot(1);
        z.push(1, Rect { x: 25, y: 0, w: 10, h: 32 }, Act::WsGo(1));

        assert_eq!(z.hit((27.0, 10.0)), Some(&Act::WsGo(1)));
        assert_eq!(z.hit((21.0, 10.0)), Some(&Act::VolMute));
        assert_eq!(z.hit((5.0, 10.0)), Some(&Act::PopupToggle("cal")));
        assert_eq!(z.hit((150.0, 10.0)), None);

        let cap_before = z.slots[0].capacity();
        z.clear_all();
        assert_eq!(z.hit((5.0, 10.0)), None);
        assert_eq!(z.slots[0].capacity(), cap_before);
    }
}
