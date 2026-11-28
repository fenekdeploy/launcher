package to.fenek.skins.agent;

import to.fenek.skins.game.SafeLine;
import net.minecraft.client.GuiMessageTag;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MessageSignature;

/**
 * The safe chat's hook for 1.19.1 to 1.20.1, where a player's line comes straight to
 * the {@code addMessage} that also takes its signature and tag; the others come there from
 * {@code addMessage(Component)}, which {@link AgentHooks#shot} already checked. Read by
 * {@link Agent} as {@link AgentHooks} is.
 */
public final class ChatHooks {
    private ChatHooks() {}

    /** First thing in {@code ChatComponent.addMessage(Component, MessageSignature, GuiMessageTag)}. */
    public static Component safe(Component message, ChatComponent chat, MessageSignature signature, GuiMessageTag tag) {
        return SafeLine.player(message);
    }

    /** Never called: {@link Agent} reads which method the hook goes into from here. */
    static void targets(ChatComponent chat, Component message, MessageSignature signature, GuiMessageTag tag) {
        chat.addMessage(message, signature, tag);
        safe(message, chat, signature, tag);
    }
}
