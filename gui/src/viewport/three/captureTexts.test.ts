// @vitest-environment happy-dom
// The texts of a captured frame (an exported animation): a value of several lines is written line under line.

import * as THREE from "three";
import { CSS2DObject } from "three/examples/jsm/renderers/CSS2DRenderer.js";
import { expect, it } from "vitest";

import { ThreeViewport } from "./ThreeViewport";

it("writes the lines of a value under each other from one left edge, the block about its point", () => {
  const el = document.createElement("div");
  el.textContent = "FX 10.5\nFZ -120.25";
  Object.assign(el.style, { fontSize: "10px", fontWeight: "400", fontFamily: "sans-serif", color: "rgb(0, 0, 0)", opacity: "1" });
  document.body.append(el);
  const label = new CSS2DObject(el);
  const scene = new THREE.Scene();
  scene.add(label);
  const camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 10);
  camera.position.z = 5;
  camera.updateMatrixWorld();
  camera.updateProjectionMatrix();

  // Letters 6 px wide; what is written, and where its left edge comes.
  const written: { text: string; left: number; y: number }[] = [];
  const ctx = {
    textAlign: "center",
    textBaseline: "",
    font: "",
    fillStyle: "",
    measureText: (s: string) => ({ width: 6 * s.length }),
    fillText(text: string, x: number, y: number) {
      written.push({ text, left: ctx.textAlign === "center" ? x - 3 * text.length : x, y });
    },
  };
  const view = { labels: { domElement: document.createElement("div") }, scene };
  const draw = ThreeViewport.prototype["drawTexts"] as unknown as (this: unknown, ...a: unknown[]) => void;
  draw.call(view, ctx, camera, 400, 200, 2);

  // 20 px letters, lines 1.2 times that apart, the wider line centred on the middle of the frame.
  expect(written).toEqual([
    { text: "FX 10.5", left: 170, y: 88 },
    { text: "FZ -120.25", left: 170, y: 112 },
  ]);
});
