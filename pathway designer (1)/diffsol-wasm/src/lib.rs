use diffsol::{BdfState, NalgebraLU, NalgebraMat, NalgebraVec, OdeBuilder, OdeSolverMethod};

#[link(wasm_import_module = "pathway")]
extern "C" {
    fn derivative(time: f64, state: *const f64, output: *mut f64, len: usize);
    fn sample(time: f64, state: *const f64, len: usize);
    fn report_error(message: *const u8, len: usize);
    fn allow_negative(index: usize) -> i32;
    fn yield_requested() -> i32;
}

fn rhs(time: f64, state: &[f64], output: &mut [f64]) {
    unsafe { derivative(time, state.as_ptr(), output.as_mut_ptr(), state.len()) };
}

fn integrate(
    initial: &[f64],
    start: f64,
    end: f64,
    rtol: f64,
    max_steps: usize,
) -> Result<usize, String> {
    if initial.is_empty()
        || initial.iter().enumerate().any(|(i, value)| {
            !value.is_finite() || (*value < 0.0 && unsafe { allow_negative(i) } == 0)
        })
        || !start.is_finite()
        || !end.is_finite()
        || !(end - start).is_finite()
        || end <= start
        || !rtol.is_finite()
        || rtol <= 0.0
        || max_steps == 0
    {
        return Err(
            "Invalid Diffsol initial conditions, interval, tolerance or step limit.".into(),
        );
    }
    let atol: Vec<f64> = initial
        .iter()
        .map(|value| {
            if *value == 0.0 {
                1e-14
            } else {
                (value.abs() * 1e-9).max(1e-24)
            }
        })
        .collect();
    let problem = OdeBuilder::<NalgebraMat<f64>>::new()
        .t0(start)
        .h0(((end - start) * 1e-6).min(1e-3))
        .rtol(rtol)
        .atol(atol.clone())
        .rhs_implicit(
            |state, _parameters, time, output| rhs(time, state, output),
            |state, _parameters, time, direction, output| {
                // Scale the finite-difference Jv to the species' concentration scales.
                let norm = direction
                    .iter()
                    .enumerate()
                    .map(|(i, value)| value.abs() / state[i].abs().max(initial[i]).max(1e-8))
                    .fold(0.0_f64, f64::max);
                if norm == 0.0 {
                    output.fill(0.0);
                    return;
                }
                let epsilon = f64::EPSILON.sqrt() / norm;
                let shifted: Vec<f64> = state
                    .iter()
                    .zip(direction)
                    .map(|(value, delta)| value + epsilon * delta)
                    .collect();
                let mut base = vec![0.0; state.len()];
                rhs(time, state, &mut base);
                rhs(time, &shifted, output);
                for (value, base) in output.iter_mut().zip(base) {
                    *value = (*value - base) / epsilon;
                }
            },
        )
        .init(
            |_parameters, _time, state| state.copy_from_slice(initial),
            initial.len(),
        )
        .build()
        .map_err(|error| error.to_string())?;
    let mut solver = problem
        .bdf::<NalgebraLU<f64>>()
        .map_err(|error| error.to_string())?;
    solver.config_mut().maximum_number_timesteps = max_steps;
    solver
        .set_stop_time(end)
        .map_err(|error| error.to_string())?;
    unsafe { sample(start, initial.as_ptr(), initial.len()) };
    let mut steps = 0;
    let mut next_sample = 1;
    while solver.state().t < end {
        if steps >= max_steps {
            return Err(
                "Diffsol BDF step limit reached. Shorten the interval or check the rates.".into(),
            );
        }
        let previous = solver.state().t;
        solver
            .step()
            .map_err(|error| format!("Diffsol BDF: {error}"))?;
        steps += 1;
        let state = solver.state();
        if !state.t.is_finite() || state.t <= previous {
            return Err(format!("Diffsol BDF cannot advance near t={previous}."));
        }
        for (i, tolerance) in atol.iter().enumerate() {
            if !state.y[i].is_finite() {
                return Err(
                    "Concentrations overflowed. Check rates and shorten the interval.".into(),
                );
            }
            if state.y[i] < -*tolerance && unsafe { allow_negative(i) } == 0 {
                return Err(format!(
                    "Diffsol BDF produced a negative concentration near t={}. A rate may consume an exhausted species.",
                    state.t
                ));
            }
        }
        // Keep adaptive steps and fill long steps with dense output for smooth playback.
        while next_sample <= 500 {
            let time = if next_sample == 500 {
                end
            } else {
                start + (end - start) * next_sample as f64 / 500.0
            };
            if time > state.t {
                break;
            }
            if time > previous && time < state.t {
                let values = solver
                    .interpolate(time)
                    .map_err(|error| error.to_string())?;
                let values: Vec<f64> = (0..initial.len()).map(|i| values[i]).collect();
                unsafe { sample(time, values.as_ptr(), values.len()) };
            }
            next_sample += 1;
        }
        let values: Vec<f64> = (0..initial.len()).map(|i| state.y[i]).collect();
        unsafe { sample(state.t, values.as_ptr(), values.len()) };
    }
    Ok(steps)
}

pub struct LiveSession {
    initial: Vec<f64>,
    state: Option<BdfState<NalgebraVec<f64>>>,
    time: f64,
    rtol: f64,
}

impl LiveSession {
    fn advance(&mut self, end: f64, limit: usize) -> Result<usize, String> {
        if !end.is_finite() || end <= self.time || limit == 0 || limit > 256 {
            return Err("Invalid live integration interval or batch size.".into());
        }
        let initial = &self.initial;
        let atol: Vec<_> = initial
            .iter()
            .map(|v| {
                if *v == 0.0 {
                    1e-14
                } else {
                    (v.abs() * 1e-9).max(1e-24)
                }
            })
            .collect();
        let problem = OdeBuilder::<NalgebraMat<f64>>::new()
            .t0(self.time)
            .h0(((end - self.time) * 1e-6).min(1e-3))
            .rtol(self.rtol)
            .atol(atol.clone())
            .rhs_implicit(
                |state, _parameters, time, output| rhs(time, state, output),
                |state, _parameters, time, direction, output| {
                    let norm = direction
                        .iter()
                        .enumerate()
                        .map(|(i, v)| v.abs() / state[i].abs().max(initial[i].abs()).max(1e-8))
                        .fold(0.0_f64, f64::max);
                    if norm == 0.0 {
                        output.fill(0.0);
                        return;
                    }
                    let epsilon = f64::EPSILON.sqrt() / norm;
                    let shifted: Vec<_> = state
                        .iter()
                        .zip(direction)
                        .map(|(v, d)| v + epsilon * d)
                        .collect();
                    let mut base = vec![0.0; state.len()];
                    rhs(time, state, &mut base);
                    rhs(time, &shifted, output);
                    for (v, base) in output.iter_mut().zip(base) {
                        *v = (*v - base) / epsilon;
                    }
                },
            )
            .init(
                |_parameters, _time, state| state.copy_from_slice(initial),
                initial.len(),
            )
            .build()
            .map_err(|e| e.to_string())?;
        // BdfState owns the multistep difference history. Only the borrowing solver
        // shell/Jacobian is rebuilt between worker batches; no trajectory is replayed.
        let mut solver = match self.state.take() {
            Some(state) => problem.bdf_solver::<NalgebraLU<f64>>(state),
            None => problem.bdf::<NalgebraLU<f64>>(),
        }
        .map_err(|e| e.to_string())?;
        solver.config_mut().maximum_number_timesteps = limit;
        solver.set_stop_time(end).map_err(|e| e.to_string())?;
        let mut steps = 0;
        while solver.state().t < end && steps < limit {
            let previous = solver.state().t;
            solver.step().map_err(|e| format!("Diffsol BDF: {e}"))?;
            let state = solver.state();
            if !state.t.is_finite() || state.t <= previous {
                return Err(format!("Diffsol cannot advance near t={previous}."));
            }
            let values: Vec<_> = (0..initial.len()).map(|i| state.y[i]).collect();
            for (i, v) in values.iter().enumerate() {
                if !v.is_finite() || (*v < -atol[i] && unsafe { allow_negative(i) } == 0) {
                    return Err(format!("Invalid or negative concentration near t={}. Check rates consuming exhausted species.", state.t));
                }
            }
            unsafe { sample(state.t, values.as_ptr(), values.len()) };
            steps += 1;
            if unsafe { yield_requested() } != 0 {
                break;
            }
        }
        self.time = solver.state().t;
        self.state = Some(solver.into_state());
        Ok(steps)
    }
}

#[no_mangle]
/// # Safety
/// `pointer` must reference `len` initialized f64 values during this call.
pub unsafe extern "C" fn live_create(
    pointer: *const f64,
    len: usize,
    time: f64,
    rtol: f64,
) -> *mut LiveSession {
    let initial = std::slice::from_raw_parts(pointer, len);
    if len == 0
        || !time.is_finite()
        || !rtol.is_finite()
        || rtol <= 0.0
        || initial
            .iter()
            .enumerate()
            .any(|(i, v)| !v.is_finite() || (*v < 0.0 && allow_negative(i) == 0))
    {
        let error = "Invalid live Diffsol initial state or tolerance.";
        report_error(error.as_ptr(), error.len());
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(LiveSession {
        initial: initial.to_vec(),
        state: None,
        time,
        rtol,
    }))
}

#[no_mangle]
/// # Safety
/// `session` must be a live handle returned by `live_create`, exclusively borrowed.
pub unsafe extern "C" fn live_advance(session: *mut LiveSession, end: f64, limit: usize) -> i32 {
    match (&mut *session).advance(end, limit) {
        Ok(steps) => steps as i32,
        Err(error) => {
            report_error(error.as_ptr(), error.len());
            -1
        }
    }
}

#[no_mangle]
/// # Safety
/// `session` must be live and exclusively borrowed; `pointer` must reference `len` f64s.
pub unsafe extern "C" fn live_reset(
    session: *mut LiveSession,
    pointer: *const f64,
    len: usize,
) -> i32 {
    let session = &mut *session;
    let values = std::slice::from_raw_parts(pointer, len);
    if len != session.initial.len()
        || values
            .iter()
            .enumerate()
            .any(|(i, v)| !v.is_finite() || (*v < 0.0 && allow_negative(i) == 0))
    {
        let error = "Invalid live perturbation state.";
        report_error(error.as_ptr(), error.len());
        return -1;
    }
    session.initial.copy_from_slice(values);
    // A real discontinuity invalidates multistep history, but not the current time.
    session.state = None;
    0
}

#[no_mangle]
/// # Safety
/// `session` must be a live handle from `live_create`, released exactly once.
pub unsafe extern "C" fn live_free(session: *mut LiveSession) {
    drop(Box::from_raw(session));
}

#[no_mangle]
pub extern "C" fn allocate(len: usize) -> *mut f64 {
    Box::into_raw(vec![0.0; len].into_boxed_slice()) as *mut f64
}

#[no_mangle]
/// # Safety
/// `pointer` must be a live allocation from `allocate(len)`, released exactly once.
pub unsafe extern "C" fn release(pointer: *mut f64, len: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
        pointer, len,
    )));
}

#[no_mangle]
/// # Safety
/// `pointer` must reference `len` initialized f64 values for the duration of this call.
pub unsafe extern "C" fn solve(
    pointer: *const f64,
    len: usize,
    start: f64,
    end: f64,
    rtol: f64,
    max_steps: usize,
) -> i32 {
    match integrate(
        std::slice::from_raw_parts(pointer, len),
        start,
        end,
        rtol,
        max_steps,
    ) {
        Ok(steps) => steps as i32,
        Err(error) => {
            report_error(error.as_ptr(), error.len());
            -1
        }
    }
}
