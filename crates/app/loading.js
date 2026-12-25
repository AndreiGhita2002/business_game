// Trunk calls this while it fetches the game. The page says how far along it
// is, and why nothing will happen where there is no WebGPU.

const say = (text) => {
  const message = document.getElementById("message");
  if (message) message.textContent = text;
};

export default function () {
  let failed = false;
  return {
    onStart: () => {
      if (navigator.gpu) return;
      failed = true;
      say("This game needs WebGPU, which this browser does not have or has turned off. "
        + "A recent Chrome, Edge or Safari should run it.");
      // Stops here, as the game would only fail in a way harder to read
      throw new Error("no WebGPU");
    },
    // The last words are said here and not in onSuccess, as by then the game
    // runs and may have put a message of its own in their place
    onProgress: ({ current, total }) =>
      say(current < total ? `Loading… ${Math.floor(current / total * 100)}%` : "Growing an island…"),
    onComplete: () => {},
    onSuccess: () => {},
    onFailure: (error) => {
      console.error(error);
      if (!failed) say("The game could not be loaded. Try reloading the page.");
    },
  };
}
