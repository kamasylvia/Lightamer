typedef struct dt_masks_point_group_t
{
  dt_mask_id_t formid;
  dt_mask_id_t parentid;
  int state;
  float opacity;
  dt_masks_refinement_t refinement; // zero-filled = no refinement
  // a user-given group name, on a group's marker. Empty = none
  char name[128];
  // a group's own opacity, on its marker, multiplying its folded mask on top
  // of its members' own opacities. 1.0 is neutral, so the v6 to v7 step sets
  // it rather than leaving it zero-filled
  float group_opacity;
  // a group made from a built-in group layout preset: "<preset id>/<group id>",
  // the key of the notes the panel shows for it. On a group's marker; empty =
  // not from a preset. No pixel depends on it
  char preset_note[64];
} dt_masks_point_group_t;
