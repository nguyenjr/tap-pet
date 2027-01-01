export type PetParticleKind = "heart" | "sparkle";

export interface PetParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  lifeMs: number;
  maxLifeMs: number;
  size: number;
  kind: PetParticleKind;
}

const MAX_PARTICLES = 24;

/**
 * Spawns a lightweight burst of heart and sparkle particles above a clicked Pet.
 */
export function spawnPetParticles(
  originX: number,
  originY: number,
  existing: PetParticle[],
): PetParticle[] {
  const burst: PetParticle[] = [
    { x: originX - 8, y: originY - 6, vx: -18, vy: -42, lifeMs: 0, maxLifeMs: 850, size: 7, kind: "heart" },
    { x: originX + 2, y: originY - 10, vx: 6, vy: -52, lifeMs: 0, maxLifeMs: 920, size: 8, kind: "heart" },
    { x: originX + 10, y: originY - 4, vx: 22, vy: -38, lifeMs: 0, maxLifeMs: 780, size: 6, kind: "sparkle" },
    { x: originX - 14, y: originY, vx: -26, vy: -30, lifeMs: 0, maxLifeMs: 720, size: 5, kind: "sparkle" },
    { x: originX + 14, y: originY - 8, vx: 18, vy: -48, lifeMs: 0, maxLifeMs: 820, size: 5, kind: "sparkle" },
  ];
  const merged = [...existing, ...burst];
  return merged.length > MAX_PARTICLES ? merged.slice(merged.length - MAX_PARTICLES) : merged;
}

/**
 * Advances particle positions and prunes expired particles.
 */
export function stepPetParticles(
  particles: readonly PetParticle[],
  dtSec: number,
): PetParticle[] {
  const dtMs = dtSec * 1000;
  const next: PetParticle[] = [];
  for (const p of particles) {
    const lifeMs = p.lifeMs + dtMs;
    if (lifeMs >= p.maxLifeMs) {
      continue;
    }
    next.push({
      ...p,
      x: p.x + p.vx * dtSec,
      y: p.y + p.vy * dtSec,
      vy: p.vy + 22 * dtSec, // gentle upward deceleration
      lifeMs,
    });
  }
  return next;
}
