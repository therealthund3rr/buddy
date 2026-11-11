import { makeBaseline, median, suggestMode, type CalibrationResult } from "./calibration";
import { decide, type Decision } from "./decision";
import { createDrinkWatcher, isDrinkingFrame } from "./drink";
import type { Metrics, VisionConfig } from "./types";

/** What the page does with the numbers of one camera window. */
export interface WindowAnalysis {
  /** One analysed frame: its numbers and how many milliseconds the analysis took. */
  add(metrics: Metrics, analysisMs: number): void;
  /**
   * The window is over. Whatever was not complete is dropped (monitoring) or reported as failed
   * (calibration). Resolves once everything this window handed over has been delivered, so the
   * backend can be told the window is over only after its last numbers arrived.
   */
  end(): Promise<void>;
}

/**
 * Regular windows: collects `samplesPerDecision` frames, decides by majority and hands the decision
 * over; then starts the next group. A group cut short by the end of the window is dropped, because
 * two samples are not a majority of three.
 */
export function monitoringAnalysis(config: VisionConfig, send: (decision: Decision) => Promise<void>): WindowAnalysis {
  let group: Metrics[] = [];
  const sent: Promise<void>[] = [];
  return {
    add(metrics) {
      group.push(metrics);
      if (group.length < config.samplesPerDecision) return;
      sent.push(send(decide(group, config.baseline, config)));
      group = [];
    },
    async end() {
      group = [];
      await Promise.all(sent);
    },
  };
}

/**
 * Drink-watch windows: the regular decisions go on (posture, distance, presence), and every frame's
 * drink cues are checked; `seen` is called once, when the drink counts. `now` is the clock in ms.
 */
export function drinkAnalysis(config: VisionConfig, send: (decision: Decision) => Promise<void>, seen: () => Promise<void>, now: () => number = () => performance.now()): WindowAnalysis {
  const regular = monitoringAnalysis(config, send);
  const watcher = createDrinkWatcher();
  const reported: Promise<void>[] = [];
  return {
    add(metrics, analysisMs) {
      regular.add(metrics, analysisMs);
      if (metrics.drink && watcher.add(isDrinkingFrame(metrics.drink), now())) reported.push(seen());
    },
    async end() {
      await regular.end();
      await Promise.all(reported);
    },
  };
}

/**
 * Calibration windows: collects `calibrationSamples` frames, then delivers the baseline (numbers),
 * the median analysis cost per frame (one number) and the suggested mode. Delivers exactly once;
 * a window that ends early delivers a failure (no baseline).
 */
export function calibrationAnalysis(config: VisionConfig, done: (result: CalibrationResult) => Promise<void>): WindowAnalysis {
  const samples: Metrics[] = [];
  const costs: number[] = [];
  let delivery: Promise<void> | null = null;

  function deliver(): Promise<void> {
    if (delivery) return delivery;
    const costMs = median(costs);
    delivery = done({ baseline: makeBaseline(samples, config.calibrationMinValid), costMs, suggested: suggestMode(costMs, config.alwaysMaxMsPerFrame) });
    return delivery;
  }

  return {
    add(metrics, analysisMs) {
      if (delivery) return;
      samples.push(metrics);
      costs.push(analysisMs);
      if (samples.length >= config.calibrationSamples) void deliver();
    },
    end: deliver,
  };
}
