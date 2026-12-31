//! Come i riquadri si dividono una finestra. Solo geometria: chi sta in un riquadro è un numero.

use eframe::egui::{Pos2, Rect, Vec2, pos2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn stacked(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
    fn after(self) -> bool {
        matches!(self, Side::Right | Side::Bottom)
    }
    /// Il lato più vicino, misurato in proporzione: in un riquadro largo e basso conta lo stesso.
    pub fn nearest(r: Rect, at: Pos2) -> Side {
        let (x, y) = ((at.x - r.left()) / r.width(), (at.y - r.top()) / r.height());
        [(x, Side::Left), (1.0 - x, Side::Right), (y, Side::Top), (1.0 - y, Side::Bottom)]
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .expect("quattro lati")
            .1
    }
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Node {
    Pane(u64),
    /// `stacked`: uno sopra l'altro. I pesi contano solo fra loro.
    Split { stacked: bool, kids: Vec<(Node, f32)> },
}

/// Il confine fra due riquadri: `path` porta alla divisione, `at` è il primo dei due.
#[derive(Clone)]
pub struct Divider {
    pub path: Vec<usize>,
    pub at: usize,
    pub stacked: bool,
    pub rect: Rect,
    /// Lo spazio che i pesi della divisione si spartiscono.
    pub room: f32,
    /// Da dove comincia il primo dei due a dove finisce il secondo.
    pub span: (f32, f32),
}

/// A cosa si è agganciato un confine.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Snap {
    /// I due vicini diventano uguali.
    Half,
    /// In linea con un altro confine.
    Line,
}

impl Divider {
    fn center(&self) -> f32 {
        if self.stacked { self.rect.center().y } else { self.rect.center().x }
    }

    /// Dove mettere questo confine se il puntatore è in `at`: vicino alla metà fra i due riquadri, o
    /// alla linea di un altro confine, ci va da sé.
    pub fn snap(&self, at: f32, all: &[Divider]) -> (f32, Option<Snap>) {
        const NEAR: f32 = 8.0;
        // I confini dentro i due vicini si spostano insieme a questo: non sono un riferimento.
        let carried = |d: &Divider| d.path.starts_with(&self.path) && d.path.get(self.path.len()).is_some_and(|k| *k == self.at || *k == self.at + 1);
        let lines = all.iter().filter(|d| d.stacked == self.stacked && (d.at != self.at || d.path != self.path) && !carried(d));
        std::iter::once(((self.span.0 + self.span.1) / 2.0, Snap::Half))
            .chain(lines.map(|d| (d.center(), Snap::Line)))
            .filter(|x| x.0 > self.span.0 && x.0 < self.span.1 && (x.0 - at).abs() < NEAR)
            .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
            .map_or((at, None), |x| (x.0, Some(x.1)))
    }
}

pub const GAP: f32 = 6.0;
const LEAST: f32 = 90.0;

impl Node {
    /// Una griglia che riempie tutto: 10 riquadri in un'area larga vengono 4 + 3 + 3.
    pub fn grid(ids: &[u64], area: Vec2) -> Node {
        let n = ids.len();
        // Una console si legge meglio larga: si mira a riquadri larghi una volta e mezza l'altezza.
        let shape = |cols: usize| {
            let (w, h) = (area.x / cols as f32, area.y / n.div_ceil(cols) as f32);
            (w / h / 1.5).ln().abs()
        };
        let cols = (1..=n).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
        let rows = n.div_ceil(cols);
        let mut left = ids;
        let mut out = vec![];
        for r in 0..rows {
            let (now, rest) = left.split_at(left.len().div_ceil(rows - r));
            left = rest;
            out.push(Self::row(false, now.iter().map(|id| Node::Pane(*id)).collect()));
        }
        Self::row(true, out)
    }

    fn row(stacked: bool, mut kids: Vec<Node>) -> Node {
        match kids.len() {
            1 => kids.remove(0),
            _ => Node::Split { stacked, kids: kids.into_iter().map(|k| (k, 1.0)).collect() },
        }
    }

    /// Gli stessi riquadri in una fila sola, uno sotto l'altro se `stacked`; ognuno tiene la sua parte.
    /// Niente se è già così.
    pub fn line(&self, stacked: bool) -> Option<Node> {
        fn walk(n: &Node, part: f32, out: &mut Vec<(Node, f32)>) {
            match n {
                Node::Pane(p) => out.push((Node::Pane(*p), part)),
                Node::Split { kids, .. } => {
                    let sum: f32 = kids.iter().map(|k| k.1).sum();
                    kids.iter().for_each(|(k, w)| walk(k, part * w / sum, out));
                }
            }
        }
        let Node::Split { stacked: now, kids } = self else { return None };
        if *now == stacked && kids.iter().all(|k| matches!(k.0, Node::Pane(_))) {
            return None;
        }
        let mut out = vec![];
        walk(self, 1.0, &mut out);
        Some(Node::Split { stacked, kids: out })
    }

    /// Su uno schermo piccolo quella fila non si legge: meglio un riquadro per volta.
    pub fn cramped(panes: &[(u64, Rect)], stacked: bool) -> bool {
        let long = |r: &Rect| if stacked { r.height() } else { r.width() };
        let sum: f32 = panes.iter().map(|x| long(&x.1)).sum();
        let least = if stacked { 120.0 } else { 220.0 };
        // Uno stretto a mano va bene, finché è quanto lo si può stringere.
        sum < least * panes.len() as f32 || panes.iter().any(|x| long(&x.1) < LEAST - 2.0 || x.1.height() < LEAST - 2.0)
    }

    /// Il primo riquadro, in alto a sinistra.
    pub fn first(&self) -> u64 {
        match self {
            Node::Pane(id) => *id,
            Node::Split { kids, .. } => kids.first().map_or(0, |k| k.0.first()),
        }
    }

    pub fn has(&self, id: u64) -> bool {
        match self {
            Node::Pane(p) => *p == id,
            Node::Split { kids, .. } => kids.iter().any(|k| k.0.has(id)),
        }
    }

    pub fn panes(&self) -> Vec<u64> {
        match self {
            Node::Pane(p) => vec![*p],
            Node::Split { kids, .. } => kids.iter().flat_map(|k| k.0.panes()).collect(),
        }
    }

    /// Mette `new` accanto a tutto questo nodo.
    pub fn beside(&mut self, side: Side, new: Node) {
        if let Node::Split { stacked, kids } = self
            && *stacked == side.stacked()
        {
            // La nuova fila prende quanto le altre in media.
            let w = kids.iter().map(|k| k.1).sum::<f32>() / kids.len() as f32;
            let i = if side.after() { kids.len() } else { 0 };
            return kids.insert(i, (new, w));
        }
        let old = std::mem::replace(self, Node::Pane(0));
        let mut kids = vec![(old, 1.0), (new, 1.0)];
        if !side.after() {
            kids.reverse();
        }
        *self = Node::Split { stacked: side.stacked(), kids };
    }

    /// Mette `new` sotto a tutto, e gliene dà la parte `share`.
    pub fn under(&mut self, new: Node, share: f32) {
        self.beside(Side::Bottom, new);
        if let Node::Split { kids, .. } = self
            && let Some((last, rest)) = kids.split_last_mut()
        {
            last.1 = rest.iter().map(|k| k.1).sum::<f32>() * share / (1.0 - share);
        }
    }

    /// Divide il riquadro `at` e mette `new` dal lato scelto.
    pub fn split(&mut self, at: u64, side: Side, new: Node) {
        match self {
            Node::Pane(p) if *p == at => self.beside(side, new),
            Node::Pane(_) => {}
            Node::Split { stacked, kids } => {
                let Some(i) = kids.iter().position(|k| k.0.has(at)) else { return };
                if *stacked == side.stacked() && kids[i].0 == Node::Pane(at) {
                    let w = kids[i].1 / 2.0;
                    kids[i].1 = w;
                    kids.insert(i + usize::from(side.after()), (new, w));
                } else {
                    kids[i].0.split(at, side, new);
                }
            }
        }
    }

    /// Per due vicini, quello con `a` e quello con `b`: `new` va fra i due, o da un lato di entrambi.
    pub fn pair(&mut self, a: u64, b: u64, side: Option<Side>, new: Node) {
        let Node::Split { stacked, kids } = self else { return };
        let find = |id: u64| kids.iter().position(|k| k.0.has(id));
        let (Some(i), Some(j)) = (find(a), find(b)) else { return };
        if i == j {
            return kids[i].0.pair(a, b, side, new);
        }
        if i + 1 != j {
            return;
        }
        let both = kids[i].1 + kids[j].1;
        match side {
            // Il nuovo prende un terzo, i due cedono in proporzione.
            None => {
                kids[i].1 *= 2.0 / 3.0;
                kids[j].1 *= 2.0 / 3.0;
                kids.insert(j, (new, both / 3.0));
            }
            Some(side) if kids.len() == 2 => self.beside(side, new),
            Some(side) => {
                let two = kids.drain(i..=j).collect();
                let mut n = Node::Split { stacked: *stacked, kids: two };
                n.beside(side, new);
                kids.insert(i, (n, both));
            }
        }
    }

    /// Dove si lascia, se è sul confine fra due vicini: al centro fra i due, alle estremità da un
    /// lato di entrambi. `inside` dice quali riquadri sono quelli portati.
    pub fn seam(&self, area: Rect, at: Pos2, inside: impl Fn(u64) -> bool) -> Option<(u64, u64, Option<Side>)> {
        let mut all = vec![];
        self.place(area, &mut vec![], &mut all);
        let mut best: Option<(f32, _)> = None;
        for d in &all {
            let (across, along, from, to) = if d.stacked { (at.y, at.x, d.rect.left(), d.rect.right()) } else { (at.x, at.y, d.rect.top(), d.rect.bottom()) };
            let (off, c) = ((across - d.center()).abs(), d.center());
            let near = ((c - d.span.0).min(d.span.1 - c) * 0.18).clamp(12.0, 80.0);
            if off > near || along < from || along > to || best.as_ref().is_some_and(|b| b.0 <= off) {
                continue;
            }
            let mut n = self;
            for i in &d.path {
                let Node::Split { kids, .. } = n else { break };
                n = &kids[*i].0;
            }
            let Node::Split { kids, .. } = n else { continue };
            let one = |k: usize| kids[k].0.panes().into_iter().find(|id| !inside(*id));
            let (Some(a), Some(b)) = (one(d.at), one(d.at + 1)) else { continue };
            let side = match ((along - from) / (to - from), d.stacked) {
                (k, false) if k < 0.3 => Some(Side::Top),
                (k, false) if k > 0.7 => Some(Side::Bottom),
                (k, true) if k < 0.3 => Some(Side::Left),
                (k, true) if k > 0.7 => Some(Side::Right),
                _ => None,
            };
            best = Some((off, (a, b, side)));
        }
        best.map(|b| b.1)
    }

    /// Toglie un riquadro; gli altri si allargano. `None` se non resta nulla.
    pub fn without(self, id: u64) -> Option<Node> {
        match self {
            Node::Pane(p) => (p != id).then_some(Node::Pane(p)),
            Node::Split { stacked, kids } => {
                let mut kids: Vec<_> = kids.into_iter().filter_map(|(k, w)| Some((k.without(id)?, w))).collect();
                match kids.len() {
                    0 => None,
                    1 => kids.pop().map(|k| k.0),
                    _ => Some(Node::Split { stacked, kids }),
                }
            }
        }
    }

    pub fn swap(&mut self, a: u64, b: u64) {
        match self {
            Node::Pane(p) if *p == a => *p = b,
            Node::Pane(p) if *p == b => *p = a,
            Node::Pane(_) => {}
            Node::Split { kids, .. } => kids.iter_mut().for_each(|k| k.0.swap(a, b)),
        }
    }

    /// Il rettangolo di ogni riquadro e i confini fra loro.
    pub fn place(&self, r: Rect, panes: &mut Vec<(u64, Rect)>, dividers: &mut Vec<Divider>) {
        self.place_in(r, &mut vec![], panes, dividers);
    }

    fn place_in(&self, r: Rect, path: &mut Vec<usize>, panes: &mut Vec<(u64, Rect)>, dividers: &mut Vec<Divider>) {
        let (stacked, kids) = match self {
            Node::Pane(p) => return panes.push((*p, r)),
            Node::Split { stacked, kids } => (*stacked, kids),
        };
        let long = if stacked { r.height() } else { r.width() };
        let room = (long - GAP * (kids.len() - 1) as f32).max(1.0);
        let sum: f32 = kids.iter().map(|k| k.1).sum();
        let cut = |a: f32, b: f32| {
            if stacked {
                Rect::from_min_max(pos2(r.left(), r.top() + a), pos2(r.right(), r.top() + b))
            } else {
                Rect::from_min_max(pos2(r.left() + a, r.top()), pos2(r.left() + b, r.bottom()))
            }
        };
        let mut from = 0.0;
        for (i, (k, w)) in kids.iter().enumerate() {
            let to = from + room * w / sum;
            path.push(i);
            k.place_in(cut(from, to), path, panes, dividers);
            path.pop();
            if i + 1 < kids.len() {
                let start = if stacked { r.top() } else { r.left() };
                let span = (start + from, start + to + GAP + room * kids[i + 1].1 / sum);
                dividers.push(Divider { path: path.clone(), at: i, stacked, rect: cut(to, to + GAP), room, span });
            }
            from = to + GAP;
        }
    }

    /// Sposta un confine di `by` punti; `None` rende uguali i due vicini.
    pub fn shift(&mut self, d: &Divider, by: Option<f32>) {
        let mut n = self;
        for i in &d.path {
            let Node::Split { kids, .. } = n else { return };
            n = &mut kids[*i].0;
        }
        let Node::Split { kids, .. } = n else { return };
        let sum: f32 = kids.iter().map(|k| k.1).sum();
        let pair = kids[d.at].1 + kids[d.at + 1].1;
        let Some(by) = by else {
            kids[d.at].1 = pair / 2.0;
            kids[d.at + 1].1 = pair / 2.0;
            return;
        };
        // Quello che cresce prende dal vicino, e quando non ne resta da quelli dopo.
        let (grows, gives): (usize, Vec<usize>) = if by > 0.0 { (d.at, (d.at + 1..kids.len()).collect()) } else { (d.at + 1, (0..=d.at).rev().collect()) };
        let mut want = by.abs() / d.room * sum;
        for i in gives {
            let least = kids[i].0.least(d.stacked) / d.room * sum;
            let give = want.min((kids[i].1 - least).max(0.0));
            kids[i].1 -= give;
            kids[grows].1 += give;
            want -= give;
        }
    }

    /// Il minimo in cui ciò che c'è dentro resta usabile.
    fn least(&self, along: bool) -> f32 {
        match self {
            Node::Pane(_) => LEAST,
            Node::Split { stacked, kids } => {
                let each = kids.iter().map(|k| k.0.least(along));
                if *stacked == along { each.sum::<f32>() + GAP * (kids.len() - 1) as f32 } else { each.fold(0.0, f32::max) }
            }
        }
    }

    /// Dove più confini si toccano: tirando lì si spostano insieme.
    pub fn crossings(all: &[Divider]) -> Vec<(Pos2, Vec<usize>)> {
        let mut out: Vec<(Pos2, Vec<usize>)> = vec![];
        for (i, v) in all.iter().enumerate().filter(|x| !x.1.stacked) {
            for (j, h) in all.iter().enumerate().filter(|x| x.1.stacked) {
                if !v.rect.expand(1.0).intersects(h.rect.expand(1.0)) {
                    continue;
                }
                let at = pos2(v.center(), h.center());
                match out.iter_mut().find(|c| c.0.distance(at) < GAP) {
                    Some(c) => c.1.extend([i, j].into_iter().filter(|k| !c.1.contains(k)).collect::<Vec<_>>()),
                    None => out.push((at, vec![i, j])),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects(n: &Node) -> (Vec<(u64, Rect)>, Vec<Divider>) {
        let (mut p, mut d) = (vec![], vec![]);
        n.place(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0 + GAP, 600.0 + GAP)), &mut p, &mut d);
        (p, d)
    }

    #[test]
    fn a_phone_lines_the_panes_up_along_its_long_side() {
        let two = |stacked, a: Node, b: Node| Node::Split { stacked, kids: vec![(a, 0.66), (b, 0.34)] };
        // Due console affiancate con la shell comune sotto, come le mette il computer.
        let grid = two(true, Node::grid(&[1, 2], Vec2::new(800.0, 300.0)), Node::Pane(3));
        let tall = grid.line(true).unwrap();
        assert_eq!(tall.panes(), [1, 2, 3]);
        assert!(tall.line(true).is_none(), "già in fila");
        // Girando il telefono e tornando indietro ognuna ha ancora la sua parte.
        assert_eq!(tall.line(false).unwrap().line(true).unwrap(), tall);
        let place = |n: &Node, w, h| {
            let mut out = vec![];
            n.place(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(w, h)), &mut out, &mut vec![]);
            out
        };
        let rects = place(&tall, 360.0, 560.0);
        assert!(rects.iter().all(|x| x.1.width() == 360.0) && !Node::cramped(&rects, true));
        // Con la tastiera aperta non ci stanno più.
        assert!(Node::cramped(&place(&tall, 360.0, 260.0), true));
        assert!(Node::cramped(&place(&tall.line(false).unwrap(), 740.0, 70.0), false));
        assert!(!Node::cramped(&place(&tall.line(false).unwrap(), 740.0, 230.0), false));
        assert!(Node::Pane(1).line(true).is_none());
    }

    #[test]
    fn splits_nest_and_same_direction_stays_flat() {
        let mut n = Node::Pane(1);
        n.split(1, Side::Right, Node::Pane(2));
        n.split(2, Side::Right, Node::Pane(3));
        assert!(matches!(&n, Node::Split { kids, .. } if kids.len() == 3));
        n.split(3, Side::Top, Node::Pane(4));
        assert_eq!(n.panes(), [1, 2, 4, 3]);
        let (p, d) = rects(&n);
        assert_eq!((p.len(), d.len()), (4, 3));
        // I riquadri coprono tutto senza sovrapporsi.
        for (i, a) in p.iter().enumerate() {
            assert!(p[i + 1..].iter().all(|b| !a.1.shrink(0.01).intersects(b.1)));
        }
        let area: f32 = p.iter().map(|x| x.1.area()).sum::<f32>() + d.iter().map(|x| x.rect.area()).sum::<f32>();
        assert!((area - (800.0 + GAP) * (600.0 + GAP)).abs() < 1.0);
    }

    #[test]
    fn removing_collapses_the_split() {
        let mut n = Node::Pane(1);
        n.split(1, Side::Bottom, Node::Pane(2));
        n.split(2, Side::Left, Node::Pane(3));
        let n = n.without(1).unwrap();
        assert_eq!(n.panes(), [3, 2]);
        let n = n.without(3).unwrap();
        assert_eq!(n, Node::Pane(2));
        assert_eq!(n.without(2), None);
    }

    #[test]
    fn dividers_snap_to_the_middle_and_to_each_other() {
        // Due righe di due: il confine sopra è a metà, quello sotto è stato spostato.
        let row = |a, b, w| (Node::Split { stacked: false, kids: vec![(Node::Pane(a), w), (Node::Pane(b), 1.0)] }, 1.0);
        let n = Node::Split { stacked: true, kids: vec![row(1, 2, 3.0), row(3, 4, 1.0)] };
        let (_, d) = rects(&n);
        let find = |path: &[usize]| d.iter().find(|d| d.path == path).unwrap();
        let (up, low) = (find(&[0]), find(&[1]));
        let half = (800.0 + GAP) / 2.0;
        assert_eq!(low.snap(half + 5.0, &d), (half, Some(Snap::Half)));
        assert_eq!(low.snap(up.center() - 5.0, &d), (up.center(), Some(Snap::Line)));
        assert_eq!(low.snap(half + 60.0, &d), (half + 60.0, None));
        // Il confine fra le righe è dell'altro verso: conta solo la sua metà.
        let rows = find(&[]);
        assert_eq!(rows.snap(100.0, &d), (100.0, None));
    }

    #[test]
    fn dividers_move_and_stop_before_hiding_a_pane() {
        let mut n = Node::Pane(1);
        n.split(1, Side::Right, Node::Pane(2));
        let d = rects(&n).1.pop().unwrap();
        n.shift(&d, Some(100.0));
        assert!((rects(&n).0[0].1.width() - 500.0).abs() < 0.1);
        n.shift(&d, Some(5000.0));
        assert!((rects(&n).0[1].1.width() - LEAST).abs() < 0.1);
        n.shift(&d, None);
        assert!((rects(&n).0[0].1.width() - 400.0).abs() < 0.1);
    }

    #[test]
    fn a_divider_pushes_the_ones_after() {
        let mut n = Node::row(false, vec![Node::Pane(1), Node::Pane(2), Node::Pane(3)]);
        let d = rects(&n).1.remove(0);
        n.shift(&d, Some(300.0));
        let w: Vec<f32> = rects(&n).0.iter().map(|x| x.1.width()).collect();
        assert!((w[1] - LEAST).abs() < 0.1 && w[2] < 220.0 && w[2] > LEAST, "{w:?}");
        n.shift(&d, Some(5000.0));
        assert!(rects(&n).0[1..].iter().all(|x| (x.1.width() - LEAST).abs() < 0.1));
    }

    #[test]
    fn aligned_dividers_cross_in_one_point() {
        let n = Node::grid(&[1, 2, 3, 4], Vec2::new(900.0, 600.0));
        let d = rects(&n).1;
        let c = Node::crossings(&d);
        assert_eq!((d.len(), c.len(), c[0].1.len()), (3, 1, 3));
    }

    #[test]
    fn a_nested_divider_is_reached_by_its_path() {
        let mut n = Node::Pane(1);
        n.split(1, Side::Right, Node::Pane(2));
        n.split(2, Side::Bottom, Node::Pane(3));
        let d = rects(&n).1.into_iter().find(|d| d.stacked).unwrap();
        n.shift(&d, Some(-100.0));
        assert!((rects(&n).0[1].1.height() - 200.0).abs() < 0.1);
        assert!((rects(&n).0[0].1.height() - (600.0 + GAP)).abs() < 0.1);
    }

    #[test]
    fn on_a_seam_it_goes_between_above_or_below_both() {
        let start = Node::row(false, vec![Node::Pane(1), Node::Pane(2), Node::Pane(3)]);
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 600.0));
        let seam = |y: f32| start.seam(area, pos2(300.0, y), |_| false);
        assert_eq!(seam(300.0), Some((1, 2, None)));
        assert_eq!(seam(60.0), Some((1, 2, Some(Side::Top))));
        assert_eq!(seam(560.0), Some((1, 2, Some(Side::Bottom))));
        assert_eq!(start.seam(area, pos2(150.0, 300.0), |_| false), None);
        // Quello che si porta non fa da vicino.
        assert_eq!(start.seam(area, pos2(300.0, 300.0), |id| id == 2), None);

        let put = |side| {
            let mut n = start.clone();
            n.pair(1, 2, side, Node::Pane(9));
            let find = |id: u64| rects(&n).0.iter().find(|x| x.0 == id).unwrap().1;
            (n.panes(), find(9), find(1), find(2), find(3))
        };
        assert_eq!(put(None).0, [1, 9, 2, 3]);
        let (ids, new, a, b, c) = put(Some(Side::Top));
        assert_eq!(ids, [9, 1, 2, 3]);
        assert!(new.left() == a.left() && new.right() == b.right() && new.bottom() < a.top() && c.top() == new.top());
        let (ids, new, a, b, _) = put(Some(Side::Bottom));
        assert_eq!(ids, [1, 2, 9, 3]);
        assert!(new.left() == a.left() && new.right() == b.right() && new.top() > b.bottom());
    }

    #[test]
    fn beside_and_swap() {
        let mut n = Node::Pane(1);
        n.split(1, Side::Right, Node::Pane(2));
        n.beside(Side::Top, Node::Pane(3));
        assert_eq!(n.panes(), [3, 1, 2]);
        n.swap(3, 2);
        assert_eq!(n.panes(), [2, 1, 3]);
    }

    #[test]
    fn under_takes_its_share_of_everything() {
        for side in [Side::Right, Side::Bottom] {
            let mut n = Node::Pane(1);
            n.split(1, side, Node::Pane(2));
            n.under(Node::Pane(3), 0.25);
            let (panes, _) = rects(&n);
            let common = panes.iter().find(|p| p.0 == 3).unwrap().1;
            let all = panes.iter().map(|p| p.1.bottom()).fold(0.0, f32::max);
            assert!((common.height() / all - 0.25).abs() < 0.02 && common.bottom() == all, "{panes:?}");
        }
    }

    #[test]
    fn nearest_side_is_proportional() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 100.0));
        assert_eq!(Side::nearest(r, pos2(100.0, 50.0)), Side::Left);
        assert_eq!(Side::nearest(r, pos2(500.0, 20.0)), Side::Top);
        assert_eq!(Side::nearest(r, pos2(950.0, 60.0)), Side::Right);
    }

    #[test]
    fn ten_panes_make_a_grid() {
        let ids: Vec<u64> = (1..=10).collect();
        let n = Node::grid(&ids, Vec2::new(1600.0, 900.0));
        assert_eq!(n.panes(), ids);
        let Node::Split { stacked: true, kids } = &n else { panic!("{n:?}") };
        assert_eq!(kids.iter().map(|k| k.0.panes().len()).collect::<Vec<_>>(), [4, 3, 3]);
        assert_eq!(Node::grid(&[7], Vec2::new(10.0, 10.0)), Node::Pane(7));
    }
}
