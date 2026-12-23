package net.minecraft.client.gui.screens;

import to.fenek.skins.game.InviteMenu;

/**
 * Never loaded: the agent reads from here, as from {@code AgentHooks.targets}, which screens'
 * {@code init()} ends in {@link InviteMenu}. That method is protected, so only a class of the
 * same package can name it.
 */
final class MenuTargets {
    private MenuTargets() {}

    static void targets(PauseScreen pause, ShareToLanScreen lan) {
        pause.init();
        InviteMenu.pause(pause);
        lan.init();
        InviteMenu.lan(lan);
    }
}
