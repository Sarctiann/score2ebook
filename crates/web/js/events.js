// Progress hook the Rust side may call while it works. The worker turns these
// into messages for the page.
let sink = () => {};

export function setSink(next) {
  sink = next;
}

export function s2e_progress(done, total) {
  sink(done, total);
}
