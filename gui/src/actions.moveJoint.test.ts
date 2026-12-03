import { afterEach, beforeEach, expect, it, vi } from "vitest";

import portal from "../../tests/benchmarks/b05_portal_frame/model.json";
import { moveJoint } from "./actions";
import { backend } from "./ipc/backend";
import { normalizeModel } from "./model/ops";
import { useStore } from "./state/store";

const get = useStore.getState;

beforeEach(() => {
  get().load(normalizeModel(portal), "portal.osab", null);
  vi.spyOn(backend, "orient").mockImplementation(async (m) => {
    const model = structuredClone(m);
    const frame = model.frames[0];
    frame.nodes.reverse();
    return { model, reversed: [frame.id] };
  });
});

afterEach(() => vi.restoreAllMocks());

it("keeps an edit made between moving a joint and receiving its orientation", async () => {
  const moving = moveJoint("2", [1, 0, -1]);
  get().edit((m) => ({ ...m, title: "Revised portal" }));
  const edited = get();
  await moving;
  expect(get().model).toBe(edited.model);
  expect(get().notice).toBe(edited.notice);
});

it("applies the orientation to the moved joint and keeps the move's updated labels", async () => {
  const before = get().model;
  const moving = moveJoint("2", [1, 0, -1]);
  const moved = get().model;
  expect(moved.frames[0].label).not.toBe(before.frames[0].label);
  await moving;
  expect(get().model.frames[0]).toEqual({ ...moved.frames[0], nodes: [...moved.frames[0].nodes].reverse() });
  expect(get().past).toEqual([before]);
});
