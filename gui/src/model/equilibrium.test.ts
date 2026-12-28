import { describe, expect, it } from "vitest";

import { AMPLIFIED, judged } from "./equilibrium";

const plain = { applied: [], reactions: [], relative_error: 2e-6, residual: 1e-10 };

describe("the equilibrium check as the app shows it", () => {
  it("judges the numbers beyond round-off when the results have them", () => {
    const e = judged({ ...plain, error_beyond_roundoff: 1e-13, residual_beyond_roundoff: 1e-14, amplification: 1e5 });
    expect(e).toEqual({ error: 1e-13, residual: 1e-14, limit: 1e-6, ok: true, amplified: null });
  });

  it("judges the plain numbers of results written before the round-off rule", () => {
    expect(judged(plain)).toMatchObject({ error: 2e-6, residual: 1e-10, ok: false, amplified: null });
    expect(judged({ ...plain, relative_error: 1e-7 }).ok).toBe(true);
  });

  it("fails a value that is not a number (null in the file), never falling back to the plain one", () => {
    expect(judged({ ...plain, relative_error: 0, error_beyond_roundoff: null, residual_beyond_roundoff: 0 }).ok).toBe(false);
    expect(judged({ ...plain, relative_error: null as unknown as number }).ok).toBe(false);
  });

  it("says the amplification only above the level where a lost millionth could pass", () => {
    const at = (amplification: number) => judged({ ...plain, error_beyond_roundoff: 0, residual_beyond_roundoff: 0, amplification }).amplified;
    expect(AMPLIFIED).toBeCloseTo(2.8e8, -7);
    expect(at(1.5e8)).toBeNull();
    expect(at(1e9)).toBe(1e9);
  });

  it("judges against equilibrium.limit when present and falls back to 1e-6 when missing", () => {
    expect(judged({ ...plain, relative_error: 1.5e-6, residual: 1e-10 }).ok).toBe(false);
    expect(judged({ ...plain, relative_error: 1.5e-6, residual: 1e-10, limit: 1e-5 }).ok).toBe(true);
    expect(judged({ ...plain, error_beyond_roundoff: 1.5e-6, residual_beyond_roundoff: 1e-10 }).ok).toBe(false);
    expect(judged({ ...plain, error_beyond_roundoff: 1.5e-6, residual_beyond_roundoff: 1e-10, limit: 1e-5 }).ok).toBe(true);
  });
});
