/**
 * The start placeholder's screen and launch bar (src/styles/global.css): while the
 * core's state loads, the shell shows the shape of the feed's screen and the bar, so
 * nothing jumps when the feed draws.
 */
export function StartScreen() {
  return (
    <div className="boot-screen" aria-hidden="true">
      <div className="boot-head">
        <span />
        <div>
          <span />
          <span />
        </div>
      </div>
      <div className="boot-panels">
        <span />
        <span />
      </div>
      <div className="boot-chips">
        <span />
        <span />
        <span />
        <span />
        <span />
      </div>
      <div className="boot-mosaic">
        <div>
          <span />
          <span />
        </div>
        <div>
          <span />
          <span />
        </div>
        <div>
          <span />
          <span />
        </div>
      </div>
    </div>
  );
}

export function StartBar() {
  return (
    <div className="boot-bar" aria-hidden="true">
      <span />
    </div>
  );
}
