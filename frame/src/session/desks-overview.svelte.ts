/** Something outside the shell asked for the desks overview; the shell opens it. */
let asked = $state(0);

export const overviewAsked = () => asked;

export function showDesksOverview() {
  asked += 1;
}
