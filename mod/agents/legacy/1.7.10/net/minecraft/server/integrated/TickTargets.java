package net.minecraft.server.integrated;

import to.fenek.skins.agent.AgentHooks;

/**
 * Never loaded: the agent reads from here, as from {@code AgentHooks.targets}, that each tick of
 * the integrated server ends in {@link AgentHooks#ticked}. That method is protected, so only a
 * class of the same package can name it.
 */
final class TickTargets {
    private TickTargets() {}

    static void targets(IntegratedServer server) {
        server.tick();
        AgentHooks.ticked(server);
    }
}
