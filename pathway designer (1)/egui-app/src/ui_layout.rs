//! Geometry shared by label placement and the playback viewport, without a GUI dependency.

pub type Bounds = [f32; 4];
/// Endpoints followed by the required clearance from the segment.
pub type Segment = [f32; 5];

#[derive(Clone, Copy, Debug)]
pub struct ConcentrationRange {
    pub min: f64,
    pub max: f64,
    pub positive_min: f64,
}

#[derive(Default)]
pub struct FillHistory {
    frames: std::collections::VecDeque<(f64, Vec<ConcentrationRange>)>,
}

impl FillHistory {
    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn push(&mut self, time: f64, values: &[f64], limit: usize) {
        let previous = self
            .frames
            .back()
            .map(|(_, ranges)| ranges.as_slice())
            .unwrap_or_default();
        let ranges = values
            .iter()
            .enumerate()
            .map(|(i, &value)| {
                let old = previous.get(i).copied().unwrap_or(ConcentrationRange {
                    min: value,
                    max: value,
                    positive_min: f64::INFINITY,
                });
                ConcentrationRange {
                    min: old.min.min(value),
                    max: old.max.max(value),
                    positive_min: if value > 0.0 {
                        old.positive_min.min(value)
                    } else {
                        old.positive_min
                    },
                }
            })
            .collect();
        self.frames.push_back((time, ranges));
        while self.frames.len() > limit.max(2) {
            self.frames.pop_front();
        }
    }

    pub fn at(&self, time: f64) -> Vec<ConcentrationRange> {
        if self.frames.is_empty() {
            return Vec::new();
        }
        let upper = self
            .frames
            .partition_point(|(t, _)| *t <= time)
            .min(self.frames.len() - 1);
        let lower = upper.saturating_sub(1);
        let (a, before) = &self.frames[lower];
        let (b, after) = &self.frames[upper];
        let fraction = if b > a {
            ((time - a) / (b - a)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mix = |start: f64, end: f64| {
            if fraction <= 0.0 || start == end {
                start
            } else if fraction >= 1.0 {
                end
            } else {
                start + (end - start) * fraction
            }
        };
        before
            .iter()
            .zip(after)
            .map(|(old, new)| {
                let min = mix(old.min, new.min);
                let max = mix(old.max, new.max);
                let positive_min = if old.positive_min.is_finite() {
                    mix(old.positive_min, new.positive_min)
                } else if fraction > 0.0 {
                    new.positive_min.min(max)
                } else {
                    old.positive_min
                };
                ConcentrationRange {
                    min,
                    max,
                    positive_min,
                }
            })
            .collect()
    }
}

fn normalize(value: f64, min: f64, max: f64) -> f64 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return 0.0;
    }
    if value <= min {
        return 0.0;
    }
    if value >= max {
        return 1.0;
    }
    let span = max - min;
    if span.is_finite() {
        ((value - min) / span).clamp(0.0, 1.0)
    } else {
        let scale = min.abs().max(max.abs());
        ((value / scale - min / scale) / (max / scale - min / scale)).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum VisualizationMode {
    #[default]
    Fixed,
    Linear,
    Log,
    Relative,
    FoldChange,
    Hill,
}

impl VisualizationMode {
    pub const ALL: [Self; 6] = [
        Self::Fixed,
        Self::Linear,
        Self::Log,
        Self::Relative,
        Self::FoldChange,
        Self::Hill,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed Concentration Scale",
            Self::Linear => "Linear Min-Max",
            Self::Log => "Log-Scaled Min-Max",
            Self::Relative => "Relative to Initial Concentration",
            Self::FoldChange => "Log\u{2082} Fold Change",
            Self::Hill => "Hill/Sigmoid Activation",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Fixed => {
                "Concentration / full-scale concentration: zero is empty and the chosen maximum is full. A fixed, shared scale lets positive species show color and depletion visibly drain nodes. Initially uses the largest starting concentration (or 1 if all are zero), then stays fixed. Adjust the maximum without changing simulation values."
            }
            Self::Linear => {
                "Linear scaling: (x - min) / (max - min). The species' observed minimum is empty and maximum is full. Ranges expand during the run; decreasing species can stay empty even when positive. Use Fixed Concentration Scale to see them drain."
            }
            Self::Log => {
                "Normalize log(1 + x) between log(1 + min) and log(1 + max). Useful for wide concentration ranges while retaining zero without a pseudocount. Negative concentrations are treated as zero for this display only; an unvarying range is empty."
            }
            Self::Relative => {
                "Normalize x / starting concentration between the species' observed minimum and maximum ratios. Useful for proportional responses relative to baseline. With a fixed positive baseline this is mathematically identical to Linear Min-Max. Nonpositive baselines and unvarying ranges are shown empty."
            }
            Self::FoldChange => {
                "Normalize log2(x / starting concentration) between the observed finite fold-change extrema: lowest = empty, highest = full. Highlights proportional activation/inhibition; baseline is not necessarily half full. Nonpositive concentrations/baselines are undefined and shown empty; zero is excluded from the finite logarithmic range. Unvarying ranges are empty."
            }
            Self::Hill => {
                "Saturating response c^n / (K^n + c^n). K is the half-saturation concentration (50% fill), n controls cooperativity/steepness. Useful for threshold-like biological responses; these display parameters do not change reaction kinetics."
            }
        }
    }

    pub fn fill(
        self,
        concentration: f64,
        range: ConcentrationRange,
        initial: f64,
        hill_n: f64,
        hill_k: f64,
        full_scale: f64,
    ) -> f64 {
        if !concentration.is_finite() {
            return 0.0;
        }
        let c = concentration.max(0.0);
        let ConcentrationRange {
            min,
            max,
            positive_min,
        } = range;
        let value = match self {
            Self::Fixed => normalize(c, 0.0, full_scale),
            Self::Linear => normalize(concentration, min, max),
            Self::Log => normalize(c.ln_1p(), min.max(0.0).ln_1p(), max.max(0.0).ln_1p()),
            Self::Relative => {
                if initial > 0.0 {
                    let ratios = [concentration / initial, min / initial, max / initial];
                    if ratios.iter().all(|v| v.is_finite()) && ratios[2] > ratios[1] {
                        normalize(ratios[0], ratios[1], ratios[2])
                    } else {
                        // The fixed positive baseline cancels, avoiding ratio overflow/underflow.
                        normalize(concentration, min, max)
                    }
                } else {
                    0.0
                }
            }
            Self::FoldChange => {
                if initial > 0.0 && c > 0.0 {
                    normalize(
                        c.log2() - initial.log2(),
                        positive_min.log2() - initial.log2(),
                        max.log2() - initial.log2(),
                    )
                } else {
                    0.0
                }
            }
            Self::Hill => {
                if c == 0.0
                    || !hill_n.is_finite()
                    || !hill_k.is_finite()
                    || hill_n <= 0.0
                    || hill_k <= 0.0
                {
                    return 0.0;
                }
                let z = hill_n * (c.ln() - hill_k.ln());
                if z >= 0.0 {
                    1.0 / (1.0 + (-z).exp())
                } else {
                    let exp = z.exp();
                    exp / (1.0 + exp)
                }
            }
        };
        value.clamp(0.0, 1.0)
    }
}

pub fn particle_offsets(length: f32, distance: f32) -> Vec<f32> {
    if !length.is_finite() || length <= 0.0 || !distance.is_finite() {
        return Vec::new();
    }
    let count = (length / 18.0).ceil().clamp(2.0, 512.0) as usize;
    let gap = length / count as f32;
    let phase = distance.rem_euclid(gap);
    (0..count)
        .map(|i| (phase + i as f32 * gap).rem_euclid(length))
        .collect()
}

pub fn simulation_setup(start: &str, end: &str, steps: &str) -> Result<[f64; 3], String> {
    let mut values = [0.0; 3];
    for (i, (name, text)) in [("Start", start), ("End", end), ("Steps", steps)]
        .iter()
        .enumerate()
    {
        values[i] = text
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("Enter a finite number for {name}."))?;
        if !values[i].is_finite() {
            return Err(format!("{name} must be finite."));
        }
    }
    let [start, end, steps] = values;
    if end <= start || !(end - start).is_finite() {
        return Err("End must be greater than Start, with a finite interval.".into());
    }
    if steps <= 0.0 || start.abs().max(end.abs()) + steps == start.abs().max(end.abs()) {
        return Err("Steps must be positive and large enough to display at this interval.".into());
    }
    Ok(values)
}

pub fn displayed_time(time: f64, start: f64, steps: f64) -> f64 {
    let index = ((time - start) / steps).max(0.0);
    let tolerance = 8.0 * f64::EPSILON * index.max(1.0);
    (start + (index + tolerance).floor() * steps).min(time.max(start))
}

pub fn time_ticks(view: [f64; 2], start: f64, steps: f64, max_labels: usize) -> Vec<f64> {
    if !view.iter().all(|v| v.is_finite())
        || view[1] <= view[0]
        || !steps.is_finite()
        || steps <= 0.0
    {
        return Vec::new();
    }
    let stride = ((view[1] - view[0]) / steps / max_labels.max(1) as f64)
        .ceil()
        .max(1.0);
    let spacing = steps * stride;
    if !spacing.is_finite() {
        return Vec::new();
    }
    let first = ((view[0] - start) / spacing).ceil();
    (0..=max_labels.max(1) + 1)
        .map(|i| start + (first + i as f64) * spacing)
        .filter(|t| t.is_finite() && *t >= view[0] && *t <= view[1])
        .collect()
}

pub fn time_label(value: f64, start: f64, steps: f64) -> String {
    let decimal_places = |number: f64| {
        let text = format!("{number:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap();
        let fraction = mantissa
            .split_once('.')
            .map_or(0, |(_, part)| part.len() as i32);
        (fraction - exponent.parse::<i32>().unwrap()).max(0) as usize
    };
    let decimals = decimal_places(start).max(decimal_places(steps));
    if decimals <= 12 && value.abs() < 1e12 {
        let text = format!("{value:.decimals$}");
        if decimals == 0 {
            text
        } else {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    } else {
        let decimals = ((value.abs().max(steps).log10().floor() - steps.log10().floor()).max(0.0)
            as usize
            + 3)
        .min(16);
        format!("{value:.decimals$e}")
    }
}

pub fn advance_presentation(
    time: f64,
    head: f64,
    elapsed: f64,
    speed: f64,
    delay: &mut f64,
) -> f64 {
    let elapsed = elapsed.clamp(0.0, 0.1);
    let waiting = elapsed.min(*delay);
    *delay -= waiting;
    (time + (elapsed - waiting) * speed).min(head).max(time)
}

pub fn outline_dots(points: &[[f32; 2]], width: f32) -> (f32, Vec<[f32; 2]>) {
    let radius = (width / 2.0).max(1.25);
    let lengths: Vec<_> = points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .collect();
    let perimeter: f32 = lengths.iter().sum();
    if perimeter <= f32::EPSILON || !perimeter.is_finite() {
        return (radius, Vec::new());
    }
    let count = (perimeter / (radius * 5.0)).floor().max(1.0) as usize;
    let spacing = perimeter / count as f32;
    let mut dots = Vec::with_capacity(count);
    let mut distance = 0.0;
    for (segment, length) in points.windows(2).zip(lengths) {
        if length > 0.0 {
            while dots.len() < count && (dots.len() as f32 * spacing) < distance + length {
                let f = (dots.len() as f32 * spacing - distance) / length;
                dots.push([
                    segment[0][0] + (segment[1][0] - segment[0][0]) * f,
                    segment[0][1] + (segment[1][1] - segment[0][1]) * f,
                ]);
            }
        }
        distance += length;
    }
    (radius, dots)
}

pub fn segment_intersects(bounds: Bounds, segment: Segment) -> bool {
    let [x0, y0, x1, y1, clearance] = segment;
    let mut near = 0.0_f32;
    let mut far = 1.0_f32;
    for (origin, delta, min, max) in [
        (x0, x1 - x0, bounds[0] - clearance, bounds[2] + clearance),
        (y0, y1 - y0, bounds[1] - clearance, bounds[3] + clearance),
    ] {
        if delta.abs() < f32::EPSILON {
            if origin < min || origin > max {
                return false;
            }
        } else {
            let a = (min - origin) / delta;
            let b = (max - origin) / delta;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return false;
            }
        }
    }
    true
}

#[derive(Default)]
pub struct LabelPlacer {
    pub lines: Vec<Segment>,
    pub objects: Vec<Bounds>,
    pub labels: Vec<Bounds>,
}

impl LabelPlacer {
    fn available(&self, bounds: Bounds, owner: Option<usize>) -> bool {
        let overlaps = |other: &Bounds| {
            bounds[0] <= other[2]
                && bounds[2] >= other[0]
                && bounds[1] <= other[3]
                && bounds[3] >= other[1]
        };
        !self
            .lines
            .iter()
            .any(|line| segment_intersects(bounds, *line))
            && !self
                .objects
                .iter()
                .enumerate()
                .any(|(i, other)| Some(i) != owner && overlaps(other))
            && !self.labels.iter().any(overlaps)
    }

    pub fn place(&mut self, preferred: [f32; 2], size: [f32; 2], owner: Option<usize>) -> Bounds {
        let at = |x: f32, y: f32| {
            [
                x - size[0] / 2.0,
                y - size[1] / 2.0,
                x + size[0] / 2.0,
                y + size[1] / 2.0,
            ]
        };
        let initial = at(preferred[0], preferred[1]);
        if self.available(initial, owner) {
            self.labels.push(initial);
            return initial;
        }
        for ring in 1..=48 {
            let radius = ring as f32 * 8.0;
            for step in 0..32 {
                let angle = step as f32 * std::f32::consts::TAU / 32.0;
                let candidate = at(
                    preferred[0] + angle.cos() * radius,
                    preferred[1] + angle.sin() * radius,
                );
                if self.available(candidate, owner) {
                    self.labels.push(candidate);
                    return candidate;
                }
            }
        }
        // Dense diagrams still need a guaranteed clear position, not an overlapping fallback.
        let right = self
            .objects
            .iter()
            .chain(&self.labels)
            .map(|r| r[2])
            .chain(self.lines.iter().map(|s| s[0].max(s[2]) + s[4]))
            .fold(preferred[0], f32::max);
        let bounds = at(right + size[0] / 2.0 + 8.0, preferred[1]);
        self.labels.push(bounds);
        bounds
    }
}

pub fn follow_time(view: &mut [f64; 4], time: f64, range: [f64; 2]) {
    let span = (view[1] - view[0]).min(range[1] - range[0]);
    if span <= 0.0 || !span.is_finite() {
        return;
    }
    let left = (time - span * 0.8).clamp(range[0], range[1] - span);
    view[0] = left;
    view[1] = left + span;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_scale_shows_depleting_and_constant_species_without_tracking_their_minimum() {
        let mut range = ConcentrationRange {
            min: 2.0,
            max: 2.0,
            positive_min: 2.0,
        };
        assert_eq!(
            VisualizationMode::Fixed.fill(2.0, range, 2.0, 2.0, 1.0, 2.0),
            1.0
        );
        range.min = 1.0;
        assert_eq!(
            VisualizationMode::Fixed.fill(1.0, range, 2.0, 2.0, 1.0, 2.0),
            0.5
        );
        assert_eq!(
            VisualizationMode::Fixed.fill(0.0, range, 2.0, 2.0, 1.0, 2.0),
            0.0
        );
        assert_eq!(
            VisualizationMode::Fixed.fill(3.0, range, 2.0, 2.0, 1.0, 2.0),
            1.0
        );
        assert_eq!(
            VisualizationMode::Fixed.fill(1.0, range, 2.0, 2.0, 1.0, 4.0),
            0.25
        );
        assert_eq!(
            VisualizationMode::Fixed.fill(1e-20, range, 0.0, 2.0, 1.0, 2e-20),
            0.5
        );
    }

    #[test]
    fn particles_cover_the_entire_path_with_uniform_spacing_in_both_directions() {
        for length in [5.0, 180.0, 750.0, 1e6] {
            for distance in [-1234.5, 0.0, 5.0, 1234.5] {
                let mut offsets = particle_offsets(length, distance);
                assert!((2..=512).contains(&offsets.len()));
                offsets.sort_by(f32::total_cmp);
                let gap = length / offsets.len() as f32;
                for pair in offsets.windows(2) {
                    assert!(((pair[1] - pair[0]) - gap).abs() <= length * 1e-6);
                }
                assert!(
                    (offsets[0] + length - offsets[offsets.len() - 1] - gap).abs() <= length * 1e-6
                );
            }
        }
        assert!(particle_offsets(0.0, 1.0).is_empty());
        assert!(particle_offsets(10.0, f32::INFINITY).is_empty());
    }

    #[test]
    fn incoming_batches_do_not_change_scales_before_their_display_time() {
        let mut history = FillHistory::default();
        history.push(0.0, &[2.0, 0.0, 1.0], 5000);
        history.push(1.0, &[1.0, 1.0, 1.0], 5000);
        let earlier = history.at(0.5);
        history.push(2.0, &[0.5, 1.5, 1.0], 5000);
        let ranges = history.at(0.5);
        for (before, after) in earlier.iter().zip(&ranges) {
            assert_eq!(before.min, after.min);
            assert_eq!(before.max, after.max);
        }
        assert_eq!(ranges[0].min, 1.5);
        assert_eq!(ranges[1].max, 0.5);
        for mode in [
            VisualizationMode::Linear,
            VisualizationMode::Log,
            VisualizationMode::Relative,
            VisualizationMode::FoldChange,
        ] {
            assert_eq!(mode.fill(1.5, ranges[0], 2.0, 2.0, 1.0, 1.0), 0.0);
        }
        assert_eq!(
            VisualizationMode::Linear.fill(0.5, ranges[1], 0.0, 2.0, 1.0, 1.0),
            1.0
        );
        let ranges = history.at(1.5);
        assert_eq!(ranges[0].min, 0.75);
        assert_eq!(ranges[1].max, 1.25);
        assert_eq!(ranges[2].min, 1.0);
        assert_eq!(ranges[2].max, 1.0);
    }

    #[test]
    fn fill_history_retains_extrema_after_trimming_and_applies_discontinuities_at_their_time() {
        let mut history = FillHistory::default();
        history.push(0.0, &[2.0, 0.0], 2);
        history.push(1.0, &[4.0, 1.0], 2);
        history.push(2.0, &[3.0, 2.0], 2);
        assert_eq!(history.frames.len(), 2);
        assert_eq!(history.at(2.0)[0].min, 2.0);
        assert_eq!(history.at(2.0)[0].max, 4.0);
        assert_eq!(history.at(1.5)[1].positive_min, 1.0);
        history.push(2.0, &[8.0, 0.0], 2);
        assert_eq!(history.at(2.0)[0].max, 8.0);
        assert_eq!(history.at(2.0)[1].min, 0.0);
        assert_eq!(history.at(2.0)[1].positive_min, 1.0);
        history.clear();
        history.push(5.0, &[0.0], 2);
        history.push(6.0, &[1.0], 2);
        let range = history.at(5.5)[0];
        assert_eq!(range.min, 0.0);
        assert_eq!(range.max, 0.5);
        assert_eq!(range.positive_min, 0.5);
        assert!(history.at(5.0)[0].positive_min.is_infinite());
        assert_eq!(history.at(f64::INFINITY)[0].max, 1.0);
    }

    #[test]
    fn fill_modes_map_linear_log_and_baseline_responses() {
        let range = ConcentrationRange {
            min: 1.0,
            max: 1000.0,
            positive_min: 1.0,
        };
        let fill =
            |mode: VisualizationMode, c, initial| mode.fill(c, range, initial, 2.0, 10.0, 1.0);
        for mode in [
            VisualizationMode::Linear,
            VisualizationMode::Log,
            VisualizationMode::Relative,
            VisualizationMode::FoldChange,
        ] {
            assert_eq!(fill(mode, 1.0, 10.0), 0.0);
            assert_eq!(fill(mode, 1000.0, 10.0), 1.0);
        }
        assert_eq!(fill(VisualizationMode::Linear, 500.5, 10.0), 0.5);
        assert!(
            (fill(VisualizationMode::Log, 10.0, 10.0)
                - (11.0_f64.ln() - 2.0_f64.ln()) / (1001.0_f64.ln() - 2.0_f64.ln()))
            .abs()
                < 1e-12
        );
        assert!((fill(VisualizationMode::Relative, 500.5, 10.0) - 0.5).abs() < 1e-12);
        assert!((fill(VisualizationMode::FoldChange, 10.0, 10.0) - 1.0 / 3.0).abs() < 1e-12);
        assert!((fill(VisualizationMode::FoldChange, 100.0, 10.0) - 2.0 / 3.0).abs() < 1e-12);
        assert_eq!(fill(VisualizationMode::Hill, 10.0, 10.0), 0.5);
        assert!((fill(VisualizationMode::Hill, 20.0, 10.0) - 0.8).abs() < 1e-12);
    }

    #[test]
    fn fill_modes_handle_zero_baselines_constant_ranges_and_extreme_concentrations() {
        let range = ConcentrationRange {
            min: 0.0,
            max: 1e300,
            positive_min: 1e-300,
        };
        for mode in VisualizationMode::ALL {
            for c in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1e-300, 1.0, 1e300] {
                let fill = mode.fill(c, range, 0.0, 100.0, 1e-300, 1.0);
                assert!(fill.is_finite() && (0.0..=1.0).contains(&fill));
            }
        }
        for mode in [
            VisualizationMode::Linear,
            VisualizationMode::Log,
            VisualizationMode::Relative,
            VisualizationMode::FoldChange,
        ] {
            assert_eq!(
                mode.fill(
                    5.0,
                    ConcentrationRange {
                        min: 5.0,
                        max: 5.0,
                        positive_min: 5.0
                    },
                    5.0,
                    2.0,
                    1.0,
                    1.0
                ),
                0.0
            );
        }
        for mode in [VisualizationMode::Relative, VisualizationMode::FoldChange] {
            assert_eq!(mode.fill(5.0, range, 0.0, 2.0, 1.0, 1.0), 0.0);
        }
        assert_eq!(
            VisualizationMode::Log.fill(0.0, range, 0.0, 2.0, 1.0, 1.0),
            0.0
        );
        assert!(
            (VisualizationMode::Hill.fill(1e-9, range, 1e-10, 2.0, 1e-9, 1.0) - 0.5).abs() < 1e-12
        );
        assert_eq!(
            VisualizationMode::Hill.fill(1e300, range, 1.0, 100.0, 1e-300, 1.0),
            1.0
        );
        assert!(
            (VisualizationMode::Relative.fill(5e299, range, 1e-300, 2.0, 1.0, 1.0) - 0.5).abs()
                < 1e-12
        );
        assert!(
            (VisualizationMode::FoldChange.fill(1.0, range, 1e-300, 2.0, 1.0, 1.0) - 0.5).abs()
                < 1e-12
        );
    }

    #[test]
    fn observed_ranges_rescale_fill_and_zero_fold_changes_use_only_finite_extrema() {
        let mut range = ConcentrationRange {
            min: 1.0,
            max: 10.0,
            positive_min: 1.0,
        };
        assert_eq!(
            VisualizationMode::Linear.fill(10.0, range, 2.0, 2.0, 1.0, 1.0),
            1.0
        );
        range.max = 19.0;
        assert_eq!(
            VisualizationMode::Linear.fill(10.0, range, 2.0, 2.0, 1.0, 1.0),
            0.5
        );
        range.min = 0.0;
        range.max = 100.0;
        assert_eq!(
            VisualizationMode::FoldChange.fill(0.0, range, 2.0, 2.0, 1.0, 1.0),
            0.0
        );
        assert_eq!(
            VisualizationMode::FoldChange.fill(1.0, range, 2.0, 2.0, 1.0, 1.0),
            0.0
        );
        assert!(
            (VisualizationMode::FoldChange.fill(10.0, range, 2.0, 2.0, 1.0, 1.0) - 0.5).abs()
                < 1e-12
        );
        let small = ConcentrationRange {
            min: 0.0,
            max: 1e-20,
            positive_min: 1e-30,
        };
        assert!(
            (VisualizationMode::Log.fill(5e-21, small, 1e-30, 2.0, 1.0, 1.0) - 0.5).abs() < 1e-12
        );
    }

    #[test]
    fn simulation_setup_requires_all_fields_and_rejects_invalid_intervals_and_display_steps() {
        assert_eq!(
            simulation_setup("2", "7", "0.25").unwrap(),
            [2.0, 7.0, 0.25]
        );
        for (start, end, steps) in [
            ("", "7", "1"),
            ("2", "", "1"),
            ("2", "7", ""),
            ("NaN", "7", "1"),
            ("2", "inf", "1"),
            ("2", "2", "1"),
            ("2", "1", "1"),
            ("2", "7", "0"),
            ("2", "7", "-1"),
            ("2", "7", "NaN"),
            ("1e20", "2e20", "1"),
        ] {
            assert!(simulation_setup(start, end, steps).is_err());
        }
    }

    #[test]
    fn display_steps_quantize_only_readouts_and_align_pan_ticks_without_unbounded_labels() {
        assert!((displayed_time(2.84, 2.0, 0.25) - 2.75).abs() < 1e-12);
        assert!((displayed_time(0.3, 0.0, 0.1) - 0.3).abs() < 1e-12);
        assert_eq!(time_label(2.75, 2.0, 0.25), "2.75");
        assert_eq!(time_label(100000.25, 100000.0, 0.25), "100000.25");
        let ticks = time_ticks([2.15, 2.95], 2.0, 0.25, 5);
        assert_eq!(ticks, vec![2.25, 2.5, 2.75]);
        assert!(time_ticks([-1e6, 1e6], 0.0, 0.0001, 5).len() <= 7);
        assert!(time_ticks([0.0, 1.0], 0.0, 0.0, 5).is_empty());
    }

    #[test]
    fn presentation_moves_between_batches_without_extrapolating_the_solver() {
        let mut delay = 0.1;
        let mut time = 0.0;
        for _ in 0..5 {
            time = advance_presentation(time, 0.1, 0.02, 1.0, &mut delay);
            assert!(time.abs() < 1e-12);
        }
        let first = advance_presentation(time, 0.1, 0.016, 1.0, &mut delay);
        let second = advance_presentation(first, 0.1, 0.016, 1.0, &mut delay);
        assert!(first > 0.0 && second > first && second < 0.1);
        assert_eq!(
            advance_presentation(second, 0.1, 1.0, 20.0, &mut delay),
            0.1
        );
        assert_eq!(advance_presentation(0.1, 0.1, 0.016, 1.0, &mut delay), 0.1);
    }

    #[test]
    fn presentation_keeps_nonzero_perturbation_times_and_scales_with_playback_speed() {
        let mut delay = 0.1;
        assert_eq!(
            advance_presentation(42.0, 42.2, 0.05, 2.0, &mut delay),
            42.0
        );
        assert_eq!(advance_presentation(42.0, 42.2, 0.1, 2.0, &mut delay), 42.1);
        assert_eq!(
            advance_presentation(42.1, 42.2, 0.016, 2.0, &mut delay),
            42.132
        );
        assert_eq!(
            advance_presentation(42.2, 42.1, 0.016, 2.0, &mut delay),
            42.2
        );
    }

    #[test]
    fn boundary_dots_remain_separated_with_thin_selected_and_wide_borders() {
        let outline = [
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 60.0],
            [0.0, 60.0],
            [0.0, 0.0],
        ];
        for width in [0.2, 1.8, 3.5, 12.0] {
            let (radius, dots) = outline_dots(&outline, width);
            assert!(radius >= 1.25);
            assert!(dots.len() > 5);
            for (a, b) in dots.iter().zip(dots.iter().cycle().skip(1)) {
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) > radius * 2.0);
                assert!(a[0] == 0.0 || a[0] == 100.0 || a[1] == 0.0 || a[1] == 60.0);
            }
        }
    }

    #[test]
    fn subdivided_outline_and_duplicate_vertices_do_not_restart_dot_spacing() {
        let coarse = [
            [0.0, 0.0],
            [80.0, 0.0],
            [80.0, 40.0],
            [0.0, 40.0],
            [0.0, 0.0],
        ];
        let fine = [
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 0.0],
            [80.0, 0.0],
            [80.0, 20.0],
            [80.0, 40.0],
            [40.0, 40.0],
            [0.0, 40.0],
            [0.0, 0.0],
        ];
        let (_, a) = outline_dots(&coarse, 1.8);
        let (_, b) = outline_dots(&fine, 1.8);
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4);
        }
        assert!(outline_dots(&[[0.0, 0.0]; 3], 1.8).1.is_empty());
    }

    #[test]
    fn labels_clear_crossings_curves_and_previously_placed_labels() {
        let mut layout = LabelPlacer {
            lines: vec![
                [-100.0, -100.0, 100.0, 100.0, 3.0],
                [-100.0, 100.0, 100.0, -100.0, 3.0],
                [0.0, -100.0, 0.0, 100.0, 4.0],
                [0.0, 100.0, 100.0, 130.0, 4.0],
            ],
            objects: vec![[-10.0, -10.0, 10.0, 10.0]],
            ..Default::default()
        };
        for _ in 0..8 {
            let placed = layout.place([0.0, 20.0], [55.0, 16.0], None);
            assert!(layout.lines.iter().all(|s| !segment_intersects(placed, *s)));
            let last = layout.labels.pop().unwrap();
            assert!(layout.available(last, None));
            layout.labels.push(last);
        }
        assert!(segment_intersects(
            [0.0, 0.0, 10.0, 10.0],
            [-1.0, 5.0, 11.0, 5.0, 0.0]
        ));
        assert!(!segment_intersects(
            [0.0, 0.0, 10.0, 10.0],
            [-2.0, -1.0, -2.0, 11.0, 0.0]
        ));
    }

    #[test]
    fn crowded_label_fallback_is_clear_and_node_names_can_use_their_own_interior() {
        let mut layout = LabelPlacer {
            objects: vec![[-1000.0, -1000.0, 1000.0, 1000.0]],
            ..Default::default()
        };
        let name = layout.place([0.0, 0.0], [30.0, 12.0], Some(0));
        assert_eq!(name, [-15.0, -6.0, 15.0, 6.0]);
        let annotation = layout.place([0.0, 0.0], [30.0, 12.0], None);
        assert!(annotation[0] > 1000.0);
    }

    #[test]
    fn playback_scrolls_without_changing_zoom_or_vertical_range() {
        let mut view = [0.0, 20.0, -2.0, 8.0];
        follow_time(&mut view, 5.0, [0.0, 100.0]);
        assert_eq!(view, [0.0, 20.0, -2.0, 8.0]);
        follow_time(&mut view, 40.0, [0.0, 100.0]);
        assert_eq!(view, [24.0, 44.0, -2.0, 8.0]);
        follow_time(&mut view, 100.0, [0.0, 100.0]);
        assert_eq!(view, [80.0, 100.0, -2.0, 8.0]);
        follow_time(&mut view, 0.0, [0.0, 100.0]);
        assert_eq!(view, [0.0, 20.0, -2.0, 8.0]);
    }
}
