// Runs in the page before its own scripts in every automated check outside Chromium (which is muted by itself): the
// page plays for real but nothing is heard, and the owner's media keys and Now Playing are never taken. What the page
// asked of them is kept in `playlarkQuiet` for the check to read, and `press` acts as a media key.
(() => {
  // Everything the page sends to the speakers goes through a gain of 0.
  const speakers = Object.getOwnPropertyDescriptor(BaseAudioContext.prototype, 'destination').get;
  const silent = new WeakMap();
  Object.defineProperty(AudioContext.prototype, 'destination', {
    configurable: true,
    get() {
      let gain = silent.get(this);
      if (!gain) {
        gain = this.createGain();
        gain.gain.value = 0;
        gain.connect(speakers.call(this));
        silent.set(this, gain);
      }
      return gain;
    },
  });

  // The system shows a playing <audio> element in Now Playing, so here none really plays.
  const playing = new WeakSet();
  Object.defineProperty(HTMLMediaElement.prototype, 'paused', {
    configurable: true,
    get() {
      return !playing.has(this);
    },
  });
  HTMLMediaElement.prototype.play = function () {
    playing.add(this);
    return Promise.resolve();
  };
  HTMLMediaElement.prototype.pause = function () {
    playing.delete(this);
  };

  const handlers = {};
  const session = {
    metadata: null,
    playbackState: 'none',
    position: null,
    setActionHandler: (action, run) => void (handlers[action] = run),
    setPositionState: (position) => void (session.position = position),
  };
  Object.defineProperty(Navigator.prototype, 'mediaSession', { configurable: true, get: () => session });
  globalThis.playlarkQuiet = {
    session,
    actions: () => Object.keys(handlers),
    press: (action, details) => handlers[action]({ action, ...details }),
  };
})();
