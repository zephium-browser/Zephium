type Mode = "move" | "select";
type Tidy = "all" | "selection";

class HomeDesk {
  private editing = $state<Mode>("move");
  private active: ((who: Tidy) => void) | undefined;

  get mode() {
    return this.editing;
  }

  setMode(mode: Mode) {
    this.editing = mode;
  }

  attach(tidy: (who: Tidy) => void) {
    this.active = tidy;
    return () => {
      if (this.active === tidy) this.active = undefined;
    };
  }

  tidy(who: Tidy) {
    this.active?.(who);
  }
}

export const homeDesk = new HomeDesk();
