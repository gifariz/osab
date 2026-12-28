// The scaling of a record set: each motion's spectrum (the engine's record spectrum of
// its pair, by the set's rule and damping), the target, the factors that bring the set's mean to the ratio times the
// target over the set's period range, the spectra in the plot panel on log periods, the check line, and the factors
// written into the motions by one named command (`groundMotion.scales`).

import { useState } from "react";

import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import { backend } from "../../ipc/backend";
import { check, meanSpectrum, periodGrid, scaleFactors, valueAt } from "../../model/scaling";
import type { RecordSet, TimeFunction } from "../../model/types";
import { useStore } from "../../state/store";
import { fmt } from "../../units/numbers";
import { PlotPanel } from "../plot/PlotPanel";
import { runInForm } from "./runInForm";

interface Spectra {
  periods: number[];
  /** The target in m/s². */
  target: number[];
  motions: string[];
  /** Each motion's spectrum at factor 1, in m/s² (its functions' values times its unit). */
  spectra: number[][];
}

export function RecordScaling({ set }: { set: RecordSet }) {
  const model = useStore((s) => s.model);
  const path = useStore((s) => s.filePath);
  const [mode, setMode] = useState<"each" | "set">("each");
  const [data, setData] = useState<Spectra | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const compute = async () => {
    setError("");
    setBusy(true);
    try {
      const periods = periodGrid(0.01, 10, 61, set.periods);
      const fn = (model.spectrum_functions ?? []).find((f) => f.id === set.target.function);
      if (!fn) throw new Error(t("err.unknownFunction", { id: set.target.function }));
      const points = (await backend.spectrum(fn)).points;
      const target = periods.map((p) => valueAt(points, p) * set.target.scale);
      const spectra: number[][] = [];
      for (const id of set.motions) {
        const g = (model.ground_motions ?? []).find((x) => x.id === id);
        if (!g) throw new Error(t("err.unknownMotion", { id }));
        const fns: TimeFunction[] = [];
        for (const name of [g.h1, ...(g.h2 !== undefined ? [g.h2] : [])]) {
          const f = (model.time_functions ?? []).find((x) => x.id === name);
          if (!f) throw new Error(t("err.unknownTimeFunction", { id: name }));
          // A record file is read from beside the saved model (its copy otherwise).
          fns.push(f.file !== undefined ? (await backend.readRecord(path, f)).function : f);
        }
        const r = await backend.recordSpectrum({ functions: fns, rule: set.spectrum, damping: set.damping, periods });
        spectra.push(r.pseudo_acceleration.map((v) => v * (g.unit ?? 1)));
      }
      setData({ periods, target, motions: set.motions, spectra });
    } catch (e) {
      setData(null);
      setError(String(e instanceof Error ? e.message : e));
    } finally {
      setBusy(false);
    }
  };

  const factors = data ? scaleFactors(data.spectra, data.target, data.periods, set.periods, set.ratio, mode) : null;
  const now = data ? data.motions.map((id) => (model.ground_motions ?? []).find((g) => g.id === id)?.scale ?? 1) : null;
  const checked = data && factors ? check(meanSpectrum(data.spectra, factors), data.target, data.periods, set.periods, set.ratio) : null;
  const checkedNow = data && now ? check(meanSpectrum(data.spectra, now), data.target, data.periods, set.periods, set.ratio) : null;
  const line = (c: { ok: boolean; lowest: number; at: number }) => t(c.ok ? "sc.checkOk" : "sc.checkShort", { ratio: fmt(set.ratio), t1: fmt(set.periods[0]), t2: fmt(set.periods[1]), lowest: fmt(c.lowest), at: fmt(c.at) });

  const curves =
    data && factors
      ? [
          { label: t("sc.target"), points: data.periods.map((p, k) => [p, data.target[k]] as [number, number]), dashed: true },
          { label: t("sc.ratioTarget", { ratio: fmt(set.ratio) }), points: data.periods.map((p, k) => [p, set.ratio * data.target[k]] as [number, number]), dashed: true },
          { label: t("sc.mean"), points: meanSpectrum(data.spectra, factors).map((v, k) => [data.periods[k], v] as [number, number]) },
          ...data.motions.map((id, i) => ({ label: id, points: data.spectra[i].map((v, k) => [data.periods[k], v * factors[i]] as [number, number]) })),
        ]
      : [];

  return (
    <div className="record-scaling">
      <h4>{t("sc.title")}</h4>
      <label className="row">
        <span>{t("sc.mode")}</span>
        <select aria-label={t("sc.mode")} value={mode} onChange={(e) => setMode(e.target.value as "each" | "set")}>
          <option value="each">{t("sc.modeEach")}</option>
          <option value="set">{t("sc.modeSet")}</option>
        </select>
      </label>
      <button onClick={() => void compute()} disabled={busy}>
        {t("sc.compute")}
      </button>
      {data && factors && (
        <>
          <PlotPanel label={t("sc.plot")} x={t("sc.period")} y={t("sc.accel")} curves={curves} logX width={420} height={240} />
          <table className="data">
            <thead>
              <tr>
                <th>{t("sc.motion")}</th>
                <th>{t("sc.factorNow")}</th>
                <th>{t("sc.factor")}</th>
              </tr>
            </thead>
            <tbody>
              {data.motions.map((id, i) => (
                <tr key={id}>
                  <td>{id}</td>
                  <td>{fmt(now![i])}</td>
                  <td>{fmt(factors[i])}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {checkedNow && <p className="hint note">{t("sc.now", { line: line(checkedNow) })}</p>}
          {checked && <p className={checked.ok ? "hint note" : "hint note warning"}>{t("sc.with", { line: line(checked) })}</p>}
          <button onClick={() => runInForm(() => runCommand("groundMotion.scales", { factors: data.motions.map((id, i) => [id, factors[i]] as [string, number]) }), setError)}>{t("sc.write")}</button>
        </>
      )}
      <p className="hint">{t("sc.hint")}</p>
      {error && <p className="error">{error}</p>}
    </div>
  );
}
