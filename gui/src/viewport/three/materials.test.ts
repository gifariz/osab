import * as THREE from "three";
import { beforeAll, describe, expect, it } from "vitest";

import { CONTOUR_COLORS, CONTOUR_RGB, contourBand, rampColor } from "../../scene/areas";
import { MaterialPool, type Shared } from "./materials";

// The symbols' textures are drawn on a canvas: a stand-in that takes any drawing call.
beforeAll(() => {
  const g = new Proxy({}, { get: () => () => {} });
  (globalThis as { document?: unknown }).document ??= { createElement: () => ({ getContext: () => g }) };
});

const shared = (): Shared => ({ view: { value: new THREE.Vector2(800, 600) }, swing: { value: 1 }, dashSize: { value: 1 }, gapSize: { value: 1 }, jointScale: { value: 1 }, symbolScale: { value: 1 }, contourSwing: { value: new THREE.Vector2(0, 0) } });

/** The shader text a built-in material starts from, after its `onBeforeCompile`. */
function compiled(m: THREE.Material, lib: keyof typeof THREE.ShaderLib) {
  const shader = { vertexShader: THREE.ShaderLib[lib].vertexShader, fragmentShader: THREE.ShaderLib[lib].fragmentShader, uniforms: {} as Record<string, unknown> };
  m.onBeforeCompile(shader as unknown as THREE.WebGLProgramParametersWithUniforms, null as unknown as THREE.WebGLRenderer);
  return shader;
}

/**
 * The colour a contour's pixel at place (or value) `t` has on the screen, from the shader's own text: `owRamp` run here, its
 * linear colour turned into the screen's as the shader's last step does.
 */
function drawnColor(faces: THREE.Material): (t: number) => number[] {
  const body = /vec3 owRamp\( float t \) \{([^}]+)\}/.exec(compiled(faces, "basic").fragmentShader)![1].replace("float b =", "const b =");
  const ramp = new Function("t", "vec3", "floor", "clamp", body) as (t: number, vec3: (...c: number[]) => number[], floor: (x: number) => number, clamp: (x: number, a: number, b: number) => number) => number[];
  return (t) => {
    const linear = ramp(t, (...c) => c, Math.floor, THREE.MathUtils.clamp) as [number, number, number];
    const screen = new THREE.Color(...linear).getRGB({ r: 0, g: 0, b: 0 }, THREE.SRGBColorSpace);
    return [screen.r, screen.g, screen.b];
  };
}

/** The parts of a colour "#rrggbb", 0 to 1. */
const rgbOf = (color: string) => [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16) / 255);

describe("viewport materials", () => {
  it("add their parts to the installed three.js shaders", () => {
    const pool = new MaterialPool(shared());
    // Lines: dashes per line, and the displacement of each end.
    const line = pool.line(3, 1, true);
    expect(line.vertexShader).toContain("vDash = instanceDash;");
    expect(line.vertexShader).toContain("instanceStart + ( swing - 1.0 ) * instanceMotionStart");
    expect(line.fragmentShader).toContain("vDash > 0.5 && mod(");
    expect(line.uniforms.resolution).toBe(pool.shared.view);
    expect(pool.line(3, 1, true)).toBe(line);
    // Dots: a size per dot.
    expect(compiled(pool.dots(true), "points").vertexShader).toContain("gl_PointSize = size * psize * ( pjoint > 0.5 ? jointScale : symbolScale );");
    // Symbols: moved off the joint.
    expect(compiled(pool.glyph("fixed", "#ff0000", 26), "points").vertexShader).toContain("gl_Position.xy += anchor");
    // Faces: displacements, and contours from the corner values.
    const faces = compiled(pool.faces({ shaded: false, transparent: false, contour: true, motion: true }), "basic");
    expect(faces.vertexShader).toContain("transformed += ( swing - 1.0 ) * motion;");
    expect(faces.fragmentShader).toContain("diffuseColor.rgb = owRamp( ct );");
    // A swinging shape's contour colours follow the swing (scene/contourSwing.ts, swingRamp's rule).
    expect(faces.fragmentShader).toContain("uniform float swing;");
    expect(faces.fragmentShader).toContain("ct = abs( swing ) * ( ct + contourSwing.y ) - contourSwing.y;");
    expect(faces.fragmentShader).toContain("ct = swing * ct + ( swing - 1.0 ) * contourSwing.y;");
    expect(compiled(pool.faces({ shaded: true, transparent: true, contour: false, motion: true }), "lambert").vertexShader).toContain("motion");
    pool.dispose();
  });

  it("colour contours in 15 bands, the two outside the range for values beyond it", () => {
    const faces = compiled(new MaterialPool(shared()).faces({ shaded: false, transparent: false, contour: true, motion: false }), "basic");
    expect(faces.fragmentShader).toContain("diffuseColor.rgb = owRamp( ct );");
    expect(CONTOUR_RGB).toHaveLength(15);
    // Below the range, its 13 bands from the minimum to the maximum, above the range.
    expect([-0.01, 0, 0.5 / 13, 1.5 / 13, 0.5, 1 - 0.5 / 13, 1, 1.01].map(contourBand)).toEqual([0, 1, 1, 2, 7, 13, 13, 14]);
    expect(rampColor(-0.5)).toEqual([...CONTOUR_RGB[0]]);
    expect(rampColor(1)).toEqual([...CONTOUR_RGB[13]]);
    expect(rampColor(2)).toEqual([...CONTOUR_RGB[14]]);
  });

  it("draw each of the 15 contour colours on the screen as the legend shows it", () => {
    const pool = new MaterialPool(shared());
    // Below the range, the middle of each of its 13 bands, above the range.
    const places = [-0.5, ...Array.from({ length: 13 }, (_, k) => (k + 0.5) / 13), 1.5];
    for (const motion of [false, true]) {
      const drawn = drawnColor(pool.faces({ shaded: false, transparent: false, contour: true, motion }));
      places.forEach((t, k) => drawn(t).forEach((x, i) => expect(x, `${CONTOUR_COLORS[k]} at ${t}`).toBeCloseTo(rgbOf(CONTOUR_COLORS[k])[i], 3)));
    }
    pool.dispose();
  });
});
