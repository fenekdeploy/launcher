package net.minecraft.client.gui;

import to.fenek.skins.game.InviteMenu;

/**
 * Never loaded: the agent reads from here, as from {@code AgentHooks.targets}, which screens'
 * {@code initGui()} ends in {@link InviteMenu}. In 1.13.2 that method is protected, so only a
 * class of the same package can name it.
 */
final class MenuTargets {
    private MenuTargets() {}

    static void targets(GuiIngameMenu pause, GuiShareToLan lan) {
        pause.initGui();
        InviteMenu.pause(pause);
        lan.initGui();
        InviteMenu.lan(lan);
    }
}
