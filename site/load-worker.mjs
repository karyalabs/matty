import { registerHooks } from "node:module";

const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "cloudflare:workers") {
      return { url: "data:text/javascript,export class DurableObject { constructor(ctx) { this.ctx = ctx } }", shortCircuit: true };
    }
    return next(specifier, context);
  },
});
export const { default: worker, UsageCounter } = await import("./worker.js");
hooks.deregister();
