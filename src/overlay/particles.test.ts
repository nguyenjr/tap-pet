import { describe, expect, it } from "vitest";
import { spawnPetParticles, stepPetParticles } from "./particles";

describe("petting particles", () => {
  it("spawns bounded heart and sparkle particles and prunes them after lifetime", () => {
    let particles = spawnPetParticles(100, 80, []);
    expect(particles.length).toBe(5);
    expect(particles.some((p) => p.kind === "heart")).toBe(true);
    expect(particles.some((p) => p.kind === "sparkle")).toBe(true);

    // Move upward over 0.2s
    particles = stepPetParticles(particles, 0.2);
    expect(particles.length).toBe(5);
    expect(particles.every((p) => p.y < 80)).toBe(true);

    // After 1.0s all particles expire
    particles = stepPetParticles(particles, 1.0);
    expect(particles.length).toBe(0);
  });

  it("caps total active particles on rapid clicks", () => {
    let particles = spawnPetParticles(100, 80, []);
    for (let i = 0; i < 10; i++) {
      particles = spawnPetParticles(100, 80, particles);
    }
    expect(particles.length).toBeLessThanOrEqual(24);
  });
});
