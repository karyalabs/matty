import { registerHooks } from "node:module";

const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "cloudflare:workers") {
      return { url: "data:text/javascript,export class DurableObject {}", shortCircuit: true };
    }
    return next(specifier, context);
  },
});
export const { default: worker } = await import("./worker.js");
hooks.deregister();
