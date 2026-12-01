//! Squarified Treemap layout algorithm ported for Bulk-Uninstaller-RS.
//! Supports optional logarithmic scaling matching BCUninstaller's `SimpleTreeMap`.

use crate::model::{CertificateStatus, UninstallerType};

#[derive(Debug, Clone)]
pub struct TreemapInput {
    pub id: String,
    pub label: String,
    pub size_kb: u64,
    pub uninstaller_kind: UninstallerType,
    pub certificate: CertificateStatus,
    pub is_orphaned: bool,
    pub is_valid: bool,
}

#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub item: TreemapInput,
}

/// Computes a squarified treemap layout inside `(width, height)` for `items`.
pub fn compute_squarified_layout(
    width: f64,
    height: f64,
    items: &[TreemapInput],
    use_log_scaling: bool,
) -> Vec<TreemapRect> {
    if width <= 4.0 || height <= 4.0 || items.is_empty() {
        return Vec::new();
    }

    let mut weighted: Vec<(usize, f64)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.size_kb > 0)
        .map(|(idx, item)| (idx, item.size_kb as f64))
        .collect();

    if weighted.is_empty() {
        return Vec::new();
    }

    weighted.sort_by(|a, b| b.1.total_cmp(&a.1));

    if use_log_scaling {
        let max_val = weighted[0].1.max(1.0);
        for (_, val) in &mut weighted {
            *val = ((*val / max_val + 0.3174).log10() + 0.5) * 1.6;
        }
    }

    let total_weight: f64 = weighted.iter().map(|(_, v)| *v).sum();
    if total_weight <= 0.0 {
        return Vec::new();
    }

    let total_area = width * height;
    let scaled: Vec<(usize, f64)> = weighted
        .into_iter()
        .map(|(idx, w)| (idx, (w / total_weight) * total_area))
        .collect();

    let mut out = Vec::with_capacity(scaled.len());
    squarify_step(
        &scaled,
        Vec::new(),
        (0.0, 0.0, width, height),
        items,
        &mut out,
    );
    out
}

fn worst_aspect(row: &[(usize, f64)], short_side: f64) -> f64 {
    if row.is_empty() || short_side <= 0.0 {
        return f64::INFINITY;
    }
    let sum: f64 = row.iter().map(|(_, a)| *a).sum();
    let w2 = short_side * short_side;
    let sum2 = sum * sum;
    let mut max_ratio = 0.0f64;
    for &(_, area) in row {
        if area <= 0.0 {
            continue;
        }
        let r1 = (w2 * area) / sum2;
        let r2 = sum2 / (w2 * area);
        max_ratio = max_ratio.max(r1.max(r2));
    }
    max_ratio
}

fn squarify_step(
    remaining: &[(usize, f64)],
    row: Vec<(usize, f64)>,
    bounds: (f64, f64, f64, f64),
    items: &[TreemapInput],
    out: &mut Vec<TreemapRect>,
) {
    if remaining.is_empty() {
        layout_row(&row, bounds, items, out);
        return;
    }

    let (_, _, w, h) = bounds;
    let short_side = w.min(h).max(1.0);
    let next = remaining[0];
    let mut candidate = row.clone();
    candidate.push(next);

    if row.is_empty() || worst_aspect(&candidate, short_side) <= worst_aspect(&row, short_side) {
        squarify_step(&remaining[1..], candidate, bounds, items, out);
    } else {
        let leftover = layout_row(&row, bounds, items, out);
        squarify_step(remaining, Vec::new(), leftover, items, out);
    }
}

fn layout_row(
    row: &[(usize, f64)],
    (x, y, w, h): (f64, f64, f64, f64),
    items: &[TreemapInput],
    out: &mut Vec<TreemapRect>,
) -> (f64, f64, f64, f64) {
    let row_area: f64 = row.iter().map(|(_, a)| *a).sum();
    if row_area <= 0.0 || w <= 0.0 || h <= 0.0 {
        return (x, y, w, h);
    }

    if w >= h {
        let strip_w = (row_area / h).clamp(0.0, w);
        let mut cy = y;
        for &(idx, area) in row {
            let cell_h = if strip_w > 0.0 {
                (area / strip_w).min((y + h) - cy)
            } else {
                0.0
            };
            if strip_w >= 2.0 && cell_h >= 2.0 {
                out.push(TreemapRect {
                    x,
                    y: cy,
                    width: strip_w,
                    height: cell_h,
                    item: items[idx].clone(),
                });
            }
            cy += cell_h;
        }
        (x + strip_w, y, (w - strip_w).max(0.0), h)
    } else {
        let strip_h = (row_area / w).clamp(0.0, h);
        let mut cx = x;
        for &(idx, area) in row {
            let cell_w = if strip_h > 0.0 {
                (area / strip_h).min((x + w) - cx)
            } else {
                0.0
            };
            if cell_w >= 2.0 && strip_h >= 2.0 {
                out.push(TreemapRect {
                    x: cx,
                    y,
                    width: cell_w,
                    height: strip_h,
                    item: items[idx].clone(),
                });
            }
            cx += cell_w;
        }
        (x, y + strip_h, w, (h - strip_h).max(0.0))
    }
}
