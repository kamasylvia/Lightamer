void commit_params(dt_iop_module_t *self,
                   dt_iop_params_t *params,
                   dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  piece->enabled = dt_pipe_is_export(piece->pipe)
                  || (dt_pipe_is_image(pipe) && dt_pipe_is_image_final(pipe))
                  || _gui_fullpipe(piece);
}
