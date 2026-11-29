import { roundedPath, type Point } from "./lines";

export function trunkPath(
  parent: Point,
  children: readonly Point[],
  trunkX: number,
  radius = 12,
): string {
  if (!children.length) return "";
  const junction = { x: trunkX, y: parent.y };
  const paths: string[] = [];
  let connected = false;
  const ends = children.map(({ x, y }) => ({
    x: x - Math.sign(x - trunkX) * Math.min(6, Math.abs(x - trunkX)),
    y,
  }));
  for (const end of ends.filter((end) => end.y === parent.y)) {
    paths.push(roundedPath([connected ? junction : parent, junction, end], radius));
    connected = true;
  }
  for (const direction of [-1, 1]) {
    const side = ends
      .filter((end) => Math.sign(end.y - parent.y) === direction)
      .sort((a, b) => direction * (a.y - b.y));
    let start = connected ? junction : parent;
    let joint = junction;
    for (const end of side) {
      const bend = { x: trunkX, y: end.y };
      const curve = Math.min(radius, Math.abs(end.x - trunkX), Math.abs(end.y - joint.y) / 2);
      paths.push(roundedPath([start, joint, bend, end], curve));
      connected = true;
      start = joint = { x: trunkX, y: end.y - direction * curve };
    }
  }
  return paths.join(" ");
}
