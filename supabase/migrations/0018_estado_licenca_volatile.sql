-- estado_licenca passa a volatile: o limite de pedidos grava antes de cada chamada.
alter function public.estado_licenca(text) volatile;
notify pgrst, 'reload schema';
