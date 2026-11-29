//! The floor grid and the axes of the 3D viewer: lines in world space, sized to what is shown.
//!
//! The grid lies in the XY plane (the games' ground: Z is up) through the origin, in steps of 1, 2 or 5 times a
//! power of ten. The axes start at the origin: X red, Y green, Z blue.

/// One end of a line.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub colour: [f32; 4],
}

const MINOR: [f32; 4] = [0.62, 0.62, 0.64, 0.28];
/// Every fifth line, and the negative halves of the X and Y axes.
const MAJOR: [f32; 4] = [0.62, 0.62, 0.64, 0.6];
const X: [f32; 4] = [0.92, 0.26, 0.26, 1.0];
const Y: [f32; 4] = [0.36, 0.78, 0.3, 1.0];
const Z: [f32; 4] = [0.3, 0.5, 0.96, 1.0];

/// The grid reaches this much further than what is shown.
const MARGIN: f32 = 1.5;
/// At least this many cells from the origin to the edge.
const CELLS: f32 = 5.0;

/// The grid's cell size and the number of cells from the origin to its edge, for things that reach `extent`
/// from the origin (along X or Y).
pub fn layout(extent: f32) -> (f32, i32) {
    let half = if extent.is_finite() { extent.max(1e-3) } else { 1.0 } * MARGIN;
    let decade = 10f32.powf((half / CELLS).log10().floor());
    // The largest of 1, 2, 5 × the decade that still gives enough cells.
    let step = [5.0, 2.0, 1.0].into_iter().map(|m| m * decade).find(|s| half / s >= CELLS).unwrap_or(decade);
    (step, (half / step).ceil() as i32)
}

/// The lines of the grid and the axes around what lies between `lo` and `hi`: two vertices per line.
pub fn lines(lo: [f32; 3], hi: [f32; 3]) -> Vec<LineVertex> {
    let extent = [lo[0], lo[1], hi[0], hi[1]].into_iter().fold(0f32, |m, v| m.max(v.abs()));
    let (step, cells) = layout(extent);
    let edge = cells as f32 * step;
    let mut out = Vec::with_capacity((cells as usize * 2 + 1) * 4 + 6);
    let mut line = |a: [f32; 3], b: [f32; 3], colour: [f32; 4]| {
        out.push(LineVertex { pos: a, colour });
        out.push(LineVertex { pos: b, colour });
    };
    for i in (-cells..=cells).filter(|i| *i != 0) {
        let at = i as f32 * step;
        let colour = if i % 5 == 0 { MAJOR } else { MINOR };
        line([at, -edge, 0.0], [at, edge, 0.0], colour);
        line([-edge, at, 0.0], [edge, at, 0.0], colour);
    }
    line([-edge, 0.0, 0.0], [0.0; 3], MAJOR);
    line([0.0, -edge, 0.0], [0.0; 3], MAJOR);
    line([0.0; 3], [edge, 0.0, 0.0], X);
    line([0.0; 3], [0.0, edge, 0.0], Y);
    line([0.0; 3], [0.0, 0.0, edge], Z);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cell_size_is_a_round_number_that_gives_enough_cells() {
        // A car: about three metres from the origin.
        assert_eq!(layout(3.0), (0.5, 9));
        assert_eq!(layout(10.0), (2.0, 8));
        assert_eq!(layout(40.0), (10.0, 6));
        let (step, cells) = layout(0.02);
        assert!((step - 0.005).abs() < 1e-6 && cells == 6, "{step} {cells}");
    }

    #[test]
    fn nothing_or_nonsense_still_gives_a_grid() {
        let (step, cells) = layout(0.0);
        assert!(step > 0.0 && cells >= 5);
        assert_eq!(layout(f32::NAN), layout(1.0));
        assert_eq!(layout(f32::INFINITY), layout(1.0));
    }

    #[test]
    fn the_grid_covers_what_is_shown_from_the_origin() {
        // Off-centre: the far corner decides.
        let lines = lines([1.0, -8.0, 0.0], [3.0, -6.0, 2.0]);
        let (step, cells) = layout(8.0);
        let edge = step * cells as f32;
        assert!(edge >= 8.0);
        assert_eq!(lines.len(), (cells as usize * 2 * 2 + 5) * 2);
        assert!(lines.iter().all(|v| v.pos.iter().all(|c| c.abs() <= edge + 1e-4)));
        assert!(lines.iter().filter(|v| v.colour != Z).all(|v| v.pos[2] == 0.0), "the grid lies on the ground");
    }

    #[test]
    fn the_axes_start_at_the_origin_in_their_colours() {
        let lines = lines([-1.0; 3], [1.0; 3]);
        let axis = |colour: [f32; 4]| -> Vec<[f32; 3]> {
            lines.iter().filter(|v| v.colour == colour).map(|v| v.pos).collect()
        };
        let edge = {
            let (step, cells) = layout(1.0);
            step * cells as f32
        };
        assert_eq!(axis(X), [[0.0; 3], [edge, 0.0, 0.0]]);
        assert_eq!(axis(Y), [[0.0; 3], [0.0, edge, 0.0]]);
        assert_eq!(axis(Z), [[0.0; 3], [0.0, 0.0, edge]]);
    }

    #[test]
    fn every_fifth_line_is_stronger() {
        let lines = lines([-3.0; 3], [3.0; 3]);
        let (step, _) = layout(3.0);
        let strong = lines.iter().filter(|v| v.colour == MAJOR && v.pos[0] == 5.0 * step).count();
        assert_eq!(strong, 2, "the line at five cells along X");
        assert!(lines.iter().any(|v| v.colour == MINOR));
    }
}
