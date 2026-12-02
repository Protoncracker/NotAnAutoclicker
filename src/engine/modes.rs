//! Dispatch-mode loops behind the stable `Engine` interface.

use super::*;

impl<B: InputBackend> Engine<B> {
    /// Free run: one button, one interval, until stopped.
    pub fn run_free_run(&self) -> Result<(), String> {
        self.start();
        self.run_state.store(1, Ordering::Release);
        let outcome = self.free_run_loop();
        self.finish(outcome)
    }

    /// Cursor-independent Free Run. `resolve` must revalidate the exact foreground target and
    /// return its current screen point immediately before each down. Rejected eligibility
    /// pauses without consuming or backlogging a tick.
    pub fn run_targeted_free_run<F>(&self, mut resolve: F) -> Result<(), String>
    where
        F: FnMut() -> Result<Point, TargetPauseReason>,
    {
        self.start();
        self.run_state.store(1, Ordering::Release);
        let mut next = Instant::now();
        let mut scheduled_interval = self.interval();
        let outcome = (|| {
            while self.is_running() {
                let interval = self.interval();
                if interval != scheduled_interval {
                    // An atomic live update starts a fresh schedule. In particular, changing
                    // from uncapped to timed dispatch must not replay deadlines accumulated
                    // while no timer was active.
                    next = Instant::now();
                    scheduled_interval = interval;
                }
                if !interval.is_zero() {
                    next = saturating_add(next, interval);
                }
                match resolve() {
                    Ok(point) => {
                        self.run_state.store(1, Ordering::Release);
                        self.pause_reason.store(0, Ordering::Release);
                        self.targeted_tap(point)?;
                        if self.double_click.load(Ordering::Acquire) && self.is_running() {
                            self.targeted_tap(point)?;
                        }
                    }
                    Err(reason) => {
                        let code = match reason {
                            TargetPauseReason::Closed => 1,
                            TargetPauseReason::RecycledWindow => 2,
                            TargetPauseReason::NotForeground => 3,
                            TargetPauseReason::Minimized => 4,
                            TargetPauseReason::PointOutsideClient => 5,
                            TargetPauseReason::PointCovered => 6,
                            TargetPauseReason::InspectionDenied => 7,
                        };
                        self.pause_reason.store(code, Ordering::Release);
                        self.run_state.store(2, Ordering::Release);
                        if interval.is_zero() {
                            // Uncapped means no wait between accepted clicks. While dispatch is
                            // blocked, a bounded poll avoids burning a core on eligibility checks
                            // that cannot produce clicks.
                            std::thread::sleep(GATE_POLL);
                        }
                    }
                }
                if !interval.is_zero() {
                    wait_until(next);
                }
            }
            Ok(())
        })();
        self.finish(outcome)
    }

    fn targeted_tap(&self, point: Point) -> Result<(), String> {
        let mut held = self
            .synthetic_contact
            .lock()
            .map_err(|_| "synthetic contact ledger is unavailable".to_string())?;
        *held = Some(point);
        self.backend
            .send_targeted_pointer(TargetedPointerEvent::PrimaryDown(point))?;
        self.backend
            .send_targeted_pointer(TargetedPointerEvent::PrimaryUp(point))?;
        *held = None;
        self.clicks.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn free_run_loop(&self) -> Result<(), String> {
        let mut next = Instant::now();
        let mut scheduled_interval = self.interval();
        while self.is_running() {
            let interval = self.interval();
            if interval != scheduled_interval {
                next = Instant::now();
                scheduled_interval = interval;
            }
            if !interval.is_zero() {
                next = saturating_add(next, interval);
            }
            if self.foreground_ok() {
                self.action(MacroActionKind::Click(MouseButton::Left))?;
                if self.double_click.load(Ordering::Acquire) && self.is_running() {
                    self.action(MacroActionKind::Click(MouseButton::Left))?;
                }
            } else if interval.is_zero() {
                // Match the targeted path: uncapped throughput applies only while an eligible
                // click can be sent, not while a foreground gate is blocking dispatch.
                std::thread::sleep(GATE_POLL);
            }
            if !interval.is_zero() {
                wait_until(next);
            }
        }
        Ok(())
    }

    /// Multipoint: each point keeps its own next-fire instant and fires when due. O(N) scan per
    /// tick with N small, so a flat scan stays faster and simpler than a
    /// heap at this scale. A due-but-not-foreground point still advances its own schedule
    /// rather than firing late once the target regains focus.
    pub fn run_multipoint(&self, points: &[TargetPoint]) -> Result<(), String> {
        self.start();
        let outcome = self.multipoint_loop(points);
        self.finish(outcome)
    }

    fn multipoint_loop(&self, points: &[TargetPoint]) -> Result<(), String> {
        if points.is_empty() {
            return Ok(());
        }
        let start = Instant::now();
        let mut next: Vec<Instant> = points
            .iter()
            .map(|p| saturating_add(start, p.phase))
            .collect();
        while self.is_running() {
            let now = Instant::now();
            let mut soonest = saturating_add(now, STOP_POLL);
            for (point, due) in points.iter().zip(next.iter_mut()) {
                if *due <= now {
                    if self.foreground_ok() {
                        self.action(MacroActionKind::MoveTo(point.point))?;
                        self.action(MacroActionKind::Click(point.button))?;
                    }
                    *due = saturating_add(*due, point.interval.max(Duration::from_micros(1)));
                }
                if *due < soonest {
                    soonest = *due;
                }
            }
            wait_until(soonest);
        }
        Ok(())
    }

    /// Macro playback: sequential O(1) step advance honouring each step's own delay and the
    /// macro's repeat flag. When gated and the target is not foreground at a step's due time,
    /// the step is held pending (not consumed) and retried after `GATE_POLL` — a gated macro
    /// pauses in place rather than skipping steps or racing ahead.
    pub fn run_macro(&self, macro_: Macro) -> Result<(), String> {
        self.start();
        let outcome = self.macro_loop(macro_);
        self.finish(outcome)
    }

    fn macro_loop(&self, macro_: Macro) -> Result<(), String> {
        let mut player = MacroPlayer::new(macro_);
        let start = Instant::now();
        let mut pending: Option<(Duration, MacroActionKind)> = None;

        while self.is_running() {
            if pending.is_none() {
                pending = player.step();
            }
            // Moves out of `pending` rather than cloning it every iteration; a gated tick puts
            // it straight back below instead of leaving a clone lying around unused.
            let Some((due, action)) = pending.take() else {
                break;
            };

            wait_until(saturating_add(start, due));
            if !self.is_running() {
                break;
            }

            if !self.foreground_ok() {
                pending = Some((due, action));
                std::thread::sleep(GATE_POLL);
                continue;
            }

            self.action(action)?;
        }
        Ok(())
    }

    /// Replays a captured recording at `speed` (1.0 = original timing). A non-positive or
    /// non-finite speed falls back to 1.0 rather than dividing by zero. Gating pauses in place,
    /// same as macro playback.
    pub fn run_replay(&self, recording: Recording, speed: f64) -> Result<(), String> {
        self.start();
        let outcome = self.replay_loop(recording, speed);
        self.finish(outcome)
    }

    fn replay_loop(&self, recording: Recording, speed: f64) -> Result<(), String> {
        // `MIN_REPLAY_SPEED` keeps `after / speed` finite below: without it, a vanishingly small
        // (but finite and positive) speed can divide a real offset out to `f64::INFINITY`. That
        // alone isn't sufficient, though: even a finite quotient can exceed what `Duration` can
        // represent, which `Duration::from_secs_f64` panics on just as it does on a non-finite
        // input — `scale_duration` below (used at the `wait_until` call) is what actually
        // guards the conversion, for both cases.
        let speed = if speed.is_finite() && speed > 0.0 {
            speed.max(MIN_REPLAY_SPEED)
        } else {
            1.0
        };
        let mut player = ReplayPlayer::new(recording);
        let start = Instant::now();
        let mut pending: Option<(Duration, InputEvent)> = None;

        while self.is_running() {
            if pending.is_none() {
                pending = player
                    .step()
                    .map(|recorded| (recorded.after, recorded.event.clone()));
            }
            // Moves out of `pending` rather than cloning it every iteration (it was already
            // cloned once above, out of the borrowed player); a gated tick restores it below.
            let Some((after, event)) = pending.take() else {
                break;
            };

            wait_until(saturating_add(start, scale_duration(after, speed)));
            if !self.is_running() {
                break;
            }

            if !self.foreground_ok() {
                pending = Some((after, event));
                std::thread::sleep(GATE_POLL);
                continue;
            }

            self.dispatch_event(event)?;
        }
        Ok(())
    }

    /// Synchronous: every listed button fires on the same clock tick instead of each running
    /// its own timer and drifting apart.
    pub fn run_synchronous(
        &self,
        buttons: Vec<MouseButton>,
        interval: Duration,
    ) -> Result<(), String> {
        self.start();
        let outcome = self.synchronous_loop(&buttons, interval);
        self.finish(outcome)
    }

    fn synchronous_loop(&self, buttons: &[MouseButton], interval: Duration) -> Result<(), String> {
        if buttons.is_empty() {
            return Ok(());
        }
        let interval = interval.max(Duration::from_micros(1));
        let mut next = Instant::now();
        while self.is_running() {
            next = saturating_add(next, interval);
            if self.foreground_ok() {
                for &button in buttons {
                    self.action(MacroActionKind::Click(button))?;
                }
            }
            wait_until(next);
        }
        Ok(())
    }

    /// Long click: presses and holds until stopped, with no repeated down/up pulses. The hold
    /// is released by `finish`, on every exit path including a rejected press. Gating applies
    /// only to the initial press — once held, a focus change does not release the button by
    /// itself, matching how a physically-held mouse button behaves.
    pub fn run_long_click(&self, button: MouseButton) -> Result<(), String> {
        self.start();
        let outcome = self.long_click_loop(button);
        self.finish(outcome)
    }

    fn long_click_loop(&self, button: MouseButton) -> Result<(), String> {
        while self.is_running() && !self.foreground_ok() {
            std::thread::sleep(GATE_POLL);
        }
        if !self.is_running() {
            return Ok(());
        }

        self.action(MacroActionKind::Down(button))?;
        while self.is_running() {
            std::thread::sleep(STOP_POLL);
        }
        Ok(())
    }
}
