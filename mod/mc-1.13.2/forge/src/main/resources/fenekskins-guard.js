// "Stop the broken thing" on Forge 1.13.2, which has no Mixin: the calls that tick an
// entity, a block entity and an inventory item go through GuardSwaps, as the agent swaps
// them in the game with no loader. Only calls are swapped, never a branch added, so the
// stack map frames stay valid. Methods are named by SRG name, which the game runs with. A
// coremod cannot read system properties: without -Dfenekskins.guard the hooks only tick the
// thing, as the game's own call does.
var ASMAPI = Java.type('net.minecraftforge.coremod.api.ASMAPI');
var Opcodes = Java.type('org.objectweb.asm.Opcodes');
var MethodInsnNode = Java.type('org.objectweb.asm.tree.MethodInsnNode');
var VarInsnNode = Java.type('org.objectweb.asm.tree.VarInsnNode');

var SWAPS = 'to/fenek/skins/game/GuardSwaps';

// In the method: every call by one of these names and this descriptor takes `this` as one
// more argument and goes to the hook.
function swap(node, method, methodDesc, opcode, name, desc, hook, hookDesc) {
  for (var m = 0; m < node.methods.size(); m++) {
    var target = node.methods.get(m);
    if (target.name !== method || (methodDesc !== null && target.desc !== methodDesc)) {
      continue;
    }
    var insns = target.instructions.toArray();
    for (var i = 0; i < insns.length; i++) {
      var insn = insns[i];
      if (insn.getOpcode() === opcode && insn.name === name && insn.desc === desc) {
        target.instructions.insertBefore(insn, new VarInsnNode(Opcodes.ALOAD, 0));
        target.instructions.set(
          insn,
          new MethodInsnNode(Opcodes.INVOKESTATIC, SWAPS, hook, hookDesc, false)
        );
        target.maxStack += 1;
      }
    }
  }
}

function initializeCoreMod() {
  return {
    fenekskins_guard_world: {
      target: { type: 'CLASS', name: 'net.minecraft.world.World' },
      transformer: function (node) {
        swap(
          node,
          ASMAPI.mapMethod('func_72939_s'),
          '()V',
          Opcodes.INVOKEVIRTUAL,
          ASMAPI.mapMethod('func_72870_g'),
          '(Lnet/minecraft/entity/Entity;)V',
          'entity',
          '(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)V'
        );
        swap(
          node,
          ASMAPI.mapMethod('func_72939_s'),
          '()V',
          Opcodes.INVOKEINTERFACE,
          ASMAPI.mapMethod('func_73660_a'),
          '()V',
          'block',
          '(Ljava/lang/Object;Ljava/lang/Object;)V'
        );
        return node;
      },
    },
    fenekskins_guard_inventory: {
      target: { type: 'CLASS', name: 'net.minecraft.entity.player.InventoryPlayer' },
      transformer: function (node) {
        swap(
          node,
          ASMAPI.mapMethod('func_70429_k'),
          '()V',
          Opcodes.INVOKEVIRTUAL,
          ASMAPI.mapMethod('func_77945_a'),
          '(Lnet/minecraft/world/World;Lnet/minecraft/entity/Entity;IZ)V',
          'item',
          '(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;IZLjava/lang/Object;)V'
        );
        return node;
      },
    },
  };
}
