# Plano do LinuxFrame

O LinuxFrame será um aplicativo desktop em Rust para jogar Warframe no Linux com Steam e Proton. A janela principal reúne inventário, estatísticas, guias, preços e rotas de farm. Uma sobreposição compacta dá acesso às informações mais úteis durante o jogo, como posse de uma recompensa, preço em platina e próximas etapas de uma rota.

## Experiência durante o jogo

- **Inventário e coleção.** Navegar por abas familiares de Warframes, armas, mods, Arcanos, relíquias, recursos, companheiros, cosméticos e demais categorias. Mostrar quantidade, cópias, variantes, componentes que faltam e progresso de maestria quando disponível.
- **Como obter no perfil do item.** Ao clicar em um item no Inventário, mostrar seus diagramas, componentes, requisitos, fabricação e métodos de obtenção. Incluir missões, rotações, inimigos, relíquias, vendedores, sindicatos, jornadas e eventos quando aplicáveis.
- **Mercado no perfil do item.** Para um item negociável, mostrar cotações em platina por variante, data da atualização, volume quando disponível e link para o Warframe.market.
- **Rotas de farm.** Comparar rotas para obter um item, completar um conjunto ou gerar platina. Permitir filtrar pelo progresso da conta, pelos itens e relíquias disponíveis e pelo tempo de jogo.
- **Estatísticas.** Mostrar coleção por categoria, itens dominados, mudanças no inventário e valor negociável estimado. Validar os campos de conquistas e de progresso antes de calcular percentuais.
- **Assistente de recompensas de relíquias.** Abrir automaticamente na seleção de recompensas da fissura, comparar as opções na ordem do jogo e fechar ao fim da seleção. As preferências do popup ficam em Configurações.

## Menu lateral e trabalho restante

O menu lateral é a navegação principal do LinuxFrame. **Inventário** é a primeira entrada. Dentro dessa tela, as categorias continuam na faixa horizontal de ícones acima da grade.

| Entrada | Estado e trabalho restante |
| --- | --- |
| **Inventário** | O menu lateral já abre a grade, com ícones de categorias, busca, filtros e perfil com Resumo, Como obter e Mercado. O app roda o coletor em segundo plano e atualiza a grade, as moedas e o horário da sincronização a cada sincronização do jogo. Mods têm as categorias e a ordenação da tela do jogo. Falta ampliar a cobertura dos dados. |
| **Hoje** | Resumo do dia enquanto o app está aberto: Fundição (com aviso quando algo fica pronto), reputação diária dos sindicatos, Nightwave (feito e restante), plano de relíquias (platina, ducados, refinar a Radiante), ducados para o Baro (com aviso na chegada) e preço das rivens da conta. Concluída. |
| **Rotas de farm** | A aba **Farm** já busca qualquer item farmável, peça, recurso e moeda, com um cartão por fase do jogo, plano passo a passo, fissuras ativas, relíquias da conta, o que cai junto, boosters e platina por hora ([estudo](ROTAS.md)). Também mostra o ritmo real gravado pelo histórico, premissas ajustáveis e salvas (fase, ritmo, grupo, preço) e abre o plano da fase da conta. Concluída. |
| **Estatísticas** | Mostra as moedas ao longo das sincronizações, o valor estimado do estoque negociável, a coleção por categoria, as mudanças recentes, a maestria de equipamento (pelo XP de cada item, com o que falta upar) e a comparação entre vender peças ou o conjunto. O jogo não envia missões, junções nem conquistas no inventário. |
| **Mercado** | Conta do warframe.market com login, minhas ofertas e anunciar do inventário (veja a seção Aba Mercado). |
| **Configurações** | Idioma, estado da sincronização, cotações (atualizar todas), cache de imagens e o que o assistente de recompensas precisa do sistema. |

Na base do app, o coletor Rust já roda integrado e um banco SQLite local guarda cada sincronização, as mudanças por item e as cotações. O catálogo de itens é atualizado uma vez por dia pela API do WFCD e guardado no banco, com a cópia embutida como reserva. A sobreposição no jogo e o empacotamento para Linux completam a entrega.

## Catálogo e obtenção

| Fonte planejada | Dados a integrar |
| --- | --- |
| Warframe Public Export e catálogo WFCD | IDs internos, nomes, categorias, imagens, variantes e relações entre peças e itens montados |
| Tabelas oficiais de drops | Missão, rotação, inimigo, relíquia e probabilidade publicada |
| Wiki oficial do Warframe | Requisitos e métodos de obtenção com regras específicas ou sem probabilidade publicada |
| Warframe.market | Catálogo negociável, identificadores, variantes, ofertas e estatísticas de preço disponíveis |

O ID interno do jogo será a referência para comparar o catálogo com o inventário. Um mapeamento explícito relacionará cada item ou variante ao identificador do Warframe.market. Itens com nomes iguais, variantes Prime, mods com graduação, relíquias refinadas, peças, diagramas e conjuntos precisam de correspondência própria. Métodos de obtenção terão fonte, condições, disponibilidade e data de atualização.

O importador vai contabilizar todos os itens do catálogo negociável do Warframe.market e registrar os mapeamentos pendentes. A abrangência do catálogo inclui itens negociáveis e itens vinculados à conta. A interface vai distinguir posse confirmada, ausência em uma categoria coberta e posse ainda indeterminada.

## Sincronização com o Warframe.market

1. Validar os contratos da API, catálogo, condições de uso, limites de consultas e cobertura por plataforma antes da integração.
2. Sincronizar o catálogo de mercado e atualizar ofertas, estatísticas e variantes em segundo plano. Dar prioridade aos itens da conta, da tela aberta e das rotas ativas, com cache persistente e atualização gradual do restante do catálogo.
3. Mostrar a data da cotação e a diferença entre uma oferta observada e uma estimativa baseada no histórico disponível. Exibir preço indisponível quando a fonte tiver cobertura insuficiente.
4. Estimar o valor de estoque por item e simular vendas por peça ou por conjunto. Reservar a quantidade de cada componente usado em um conjunto para que a mesma cópia não conte duas vezes.
5. Avaliar Rivens e outros itens com atributos individuais segundo os dados que o mercado disponibilizar. Exibir a cobertura de avaliação e os limites de cada estimativa.

## Rotas de farm e rentabilidade

Cada rota representa uma sequência de atividades e requisitos, com tempo por tentativa, rotações, chances, número esperado de itens e custos. Para fissuras, considerar as relíquias que o jogador tem, o refinamento, os traços e premissas de solo ou grupo. Distinguir recompensas alternativas de recompensas que podem cair juntas ao calcular o valor esperado.

- **Obter um item.** Ordenar rotas por tempo estimado para conseguir as unidades que faltam. Mostrar requisitos ainda pendentes e considerar as peças já possuídas.
- **Gerar platina.** Estimar a platina por hora a partir das recompensas negociáveis, das chances e do tempo total, incluindo carregamento e extração. Mostrar separadamente a liquidez, os créditos usados em taxas e os consumíveis gastos. Expor a premissa de preço usada no cálculo.
- **Comparar opções.** Permitir ajustar duração, rotação, grupo, custos e preço de referência. Mostrar intervalos ou indicação de amostra baixa quando a estimativa depender de poucos dados.

O histórico do extrator informa mudanças de quantidade entre sincronizações. Para atribuir uma recompensa a uma missão e medir tempo real de farm, correlacionar o evento de conclusão com a recompensa informada pelo jogo. Quando houver apenas variação de estoque, registrar a mudança com origem indeterminada.

## Assistente de recompensas de relíquias

O popup aparece automaticamente quando a fissura oferece a escolha de recompensa. Ele acompanha as opções do jogo da esquerda para a direita, de uma a quatro, incluindo duplicadas. A escolha continua nos controles do Warframe. O popup fecha quando a tela de escolha some e se prepara para a rodada seguinte em missões contínuas. [Fissuras e recompensas no Warframe](https://www.warframe.com/en/shop/prime/resurgence)

### Implementado (primeira versão)

- **Detecção:** o EE.log escreve `Pause countdown done` ou `Got rewards` quando a escolha abre (mesmos sinais do WFInfo) e `Relic timer closed` quando ela fecha, mas o jogo grava o EE.log em blocos de 4 KB, então esses avisos chegam segundos atrasados. Por isso o app usa o log só para saber que a missão é de fissura (`"voidTier":"VoidT…"` aparece minutos antes), e durante a fissura confere 4 vezes por segundo o título da tela ("VOID FISSURE/REWARDS", cerca de 8 ms por leitura); quando o título aparece, lê as cartas, e quando some por duas leituras seguidas, a faixa fecha. O AlecaFrame e o WFInfo leem as cartas na tela (OCR). Nem o EE.log nem o coletor trazem as opções antes da escolha: o inventário chega do servidor só no fim da missão, e as cartas dos outros jogadores vêm pela conexão entre os jogadores.
- **Leitura** ([`ui/src/reward_screen.rs`](ui/src/reward_screen.rs)): captura a janela visível do Warframe pelo X11 (XWayland) e lê a faixa dos nomes (34% a 43% da altura) com o Tesseract do sistema, carregado em tempo de execução. Não depende de uma geometria fixa: uma leitura de palavras soltas diz onde estão as cartas, a cor do texto do tema é aprendida nas palavras mais confiáveis (o desenho branco ou dourado atrás do nome some), as cartas são encaixadas na grade centralizada do jogo e cada carta é lida de novo como bloco, na largura inteira. Funciona com 1 a 4 cartas e com outra escala de interface. Cada nome é comparado aos nomes das recompensas de relíquia em inglês e em português (nome do Warframe.market), por trecho e por palavras em qualquer ordem; uma carta incerta fica sem sugestão. Nos 4 prints de referência (2 do jogador, tema laranja; 1 do AlecaFrame, outra escala): 15 de 15 cartas, ~0,1 s por leitura.
- **Faixa** ([`ui/src/rewards.rs`](ui/src/rewards.rs), [`ui/src/overlay.rs`](ui/src/overlay.rs)): faz parte do próprio LinuxFrame. Enquanto a escolha está aberta, o app mostra uma janela extra transparente, sem bordas, que não recebe cliques e fica acima do jogo, sob as cartas. A janela existe desde a abertura do app, fora da tela, e na escolha só muda de lugar e desenha (aparece em menos de 0,3 s depois do aviso; o app roda sem vsync para o X11 não segurar o desenho com a janela principal coberta). Na primeira vez que aparece, ela vira uma janela não gerenciada do X11 (override-redirect): o KWin põe o jogo em tela cheia e em foco acima de qualquer janela gerenciada, inclusive "sempre no topo", e esconde as do tipo dica e notificação sobre ele; a não gerenciada fica acima, fora da barra de tarefas e sem tomar o foco; no resto do tempo essa janela não existe. Fora das missões de fissura nada é capturado: só o EE.log é lido. Por isso o LinuxFrame roda pelo X11 (XWayland), onde uma janela pode ficar acima do jogo; ele precisa estar aberto (pode estar minimizado). Cada quadro mostra o nome, a platina, os ducados, o selo de cofre, a posse e o estado do conjunto, as peças do conjunto com a quantidade e o preço do conjunto. Ducados vêm da raridade da peça nas relíquias. As linhas do EE.log em volta das recompensas ficam em `~/.local/share/linuxframe/recompensas-log.txt`, para conferir os sinais na primeira fissura.
- **Calibrar:** `linuxframe --backdrop captura.png --preview saida.png` desenha a faixa sobre uma captura da tela de recompensas; `--read-rewards captura.png` só lê os nomes. Com `LINUXFRAME_EE_LOG` e `LINUXFRAME_REWARDS_IMAGE`, o app inteiro roda com um log e uma captura de teste.
- **Validado numa fissura real:** a faixa aparece sobre o jogo assim que o título surge. Cada caixa tem um cenário em pixel art na cor da raridade (Forma, comum, incomum e rara, em `ui/assets/recompensas`) e os ícones de platina e ducado do jogo. Quando uma carta claramente vale mais, ela ganha borda âmbar e o selo **Melhor escolha** com o motivo: falta para você, mais platina ou mais ducados.
- **Escalas e rodadas:** a faixa foi conferida em 1280x720, 1920x1080, 2560x1440 e 3440x1440 (ultrawide, jogo centralizado), e a leitura rodou nas 31 capturas do diagnóstico: as telas de recompensa leem as 4 cartas; só quadros de transição falham.
- **Latência:** o registro anota quanto tempo a faixa leva da tela detectada até ter as cartas (cerca de 120 ms nas capturas de teste).
- **Falta:** conferir em rodadas contínuas e em escalas de interface diferentes da padrão. Restringir os nomes às relíquias do esquadrão ficou de fora: o log nem sempre lista todas, e a leitura já acerta as capturas testadas.

### Apresentação e decisão

- Fixar uma faixa compacta abaixo das cartas, fora da área de seleção e do cronômetro do jogo. Usar o visual do LinuxFrame, com fundo escuro translúcido, ícones pequenos e contraste alto. Deixar os números grandes e manter visível a relação entre cada carta do popup e a respectiva opção no jogo.
- Mostrar o nome, a quantidade na conta, o efeito no conjunto, os ducados e a referência em platina. O efeito no conjunto tem prioridade quando a peça está faltando ou completa um conjunto. Se o estado da conta estiver indisponível, indicar posse desconhecida.
- Destacar a opção conforme a prioridade escolhida em Configurações, entre completar coleção, platina e ducados. Exibir um motivo curto, como **Completa o conjunto**. Se os dados forem insuficientes para o critério escolhido, manter a comparação visível e deixar o destaque em aberto. Empates preservam a ordem original.
- Permitir ajustar escala, opacidade, posição, prioridade e atalho para ocultar. Usar sinais de texto e ícones além da cor. Mostrar o tempo restante apenas se a fonte fornecer um prazo confiável.

### Detecção e latência

1. Medir em fissuras reais se existe um sinal legível de abertura e encerramento da escolha que chega a tempo e identifica as recompensas e posições. Verificar primeiro eventos ou logs acessíveis. O snapshot de inventário ajuda a calcular posse, mas ainda falta confirmar uma fonte para as opções exibidas antes da escolha.
2. Se o sinal disponível for tardio ou incompleto, prototipar leitura da área das cartas com captura autorizada pelo sistema e reconhecimento local. Trabalhar com os nomes do catálogo em português e inglês. Comparar o resultado à gravação da tela e omitir sugestões para cartas cuja identificação ou posição seja incerta.
3. Manter a janela da sobreposição e o catálogo prontos antes da escolha. Pré-carregar ícones, posse, relações de conjunto e valores de ducados. Renderizar assim que houver opções confirmadas, atualizando os dados na mesma posição conforme chegarem. Medir a chegada do sinal e o tempo de renderização separadamente.
4. Usar as cotações do cache do Warframe.market que já estiverem disponíveis. Atualizar o cache em segundo plano, respeitando os limites do serviço. Uma consulta de rede nunca bloqueia a primeira renderização. Mostrar a idade da cotação ou **Sem cotação** quando faltar preço. [Regras de cache e frequência do Warframe.market](https://docs.warframe.market/docs/rules/overview/)

### Linux e validação

- Prototipar uma janela separada em Rust, transparente e sem foco, que deixe passar mouse e teclado. Testar Warframe sem bordas no X11 e no Wayland. No Wayland, usar uma superfície de sobreposição quando o compositor oferecer esse recurso. Medir tela cheia e Gamescope separadamente. Quando a sobreposição direta estiver indisponível, oferecer uma janela compacta posicionável, inclusive em outro monitor. [Protocolo Wayland de superfícies em camadas](https://wayland.app/protocols/wlr-layer-shell-unstable-v1) · [Gamescope](https://github.com/ValveSoftware/gamescope)
- Medir a latência da primeira carta visível no jogo até o primeiro quadro útil do popup, com marcações de tempo e conferência em vídeo. **Meta inicial de até 750 ms no p95**, incluindo detecção. Registrar também tempo até todas as cartas estarem corretas, falsos acionamentos, opções omitidas, CPU e memória. A meta será confirmada no protótipo.
- Validar português e inglês, missões solo e em equipe, rodadas contínuas, cartas duplicadas, desconexão ou preços vencidos, escalas de tela e mais de um monitor. Checar que o popup não toma foco nem intercepta a seleção no jogo.

## Aba Mercado (estudo da API do Warframe.market)

**Primeira versão implementada** ([`ui/src/wfm.rs`](ui/src/wfm.rs), [`ui/src/market_view.rs`](ui/src/market_view.rs)): login v1 com a chave no chaveiro do sistema, minhas ofertas (preço, quantidade, visível, vendi 1, excluir) e anunciar do inventário. Faltam o histórico de preço, o status online/no jogo/invisível pelo WebSocket, Rivens e a escolha de subtipo ao anunciar.

Estudo feito na documentação oficial (fonte em github.com/42bytes-team/wfm-docs, API v0.25.0) e nas chamadas públicas.

- **Sem login (API v2 pública, 3 pedidos/s):** catálogo `/v2/items` guardado em disco e atualizado só quando `/v2/versions` mudar; 5 melhores ofertas de compra e venda por item (`/v2/orders/item/{slug}/top`, com filtros de nível e subtipo); histórico de preço pela estatística v1 (`/v1/items/{slug}/statistics`, sem versão v2 ainda), em cache de horas; Rivens e Liches pela busca de contratos v1 (10 a 20 por minuto); a visão "vale vender" cruzando inventário e preços; alerta de lista de desejos pelo WebSocket `newOrders`, filtrado no app.
- **Com login (opcional e isolado):** o OAuth ainda não está aberto a terceiros e o login v2 é só do site; a documentação manda integrações usarem o login v1 (e-mail e senha trocados por um JWT), como o WFInfo faz. Com ele: minhas ofertas, criar, editar, fechar e excluir ofertas a partir do inventário (cada uma confirmada pela pessoa), visíveis ou invisíveis em lote e o status online/no jogo/invisível pelo WebSocket. O JWT fica no chaveiro do sistema e a senha nunca é guardada. O v1 está obsoleto e pode quebrar sem aviso.
- **Evitar:** o login v2, User-Agent de navegador, laços de consulta de listas inteiras, uma cópia do site e robôs de preço ou de troca automática.
- **Ajustes no código atual:** o User-Agent deve ganhar o endereço do projeto e o cabeçalho `Language` deve seguir o idioma do app.

## Arquitetura em Rust para Linux

Rust é o padrão para o código do LinuxFrame, incluindo coletor, scripts, ferramentas do projeto, interface, sobreposição e sincronização de dados. A adoção de outra linguagem exige uma justificativa técnica e uma comparação reproduzível com a alternativa em Rust. A decisão deve registrar as métricas relevantes, como correção, latência, CPU, memória ou custo de distribuição.

O coletor e o comparador já foram portados. As duas versões entregaram o mesmo inventário nas duas sincronizações reais testadas. Na espera, a versão Rust consumiu 0,91% de um núcleo e 3,83 MiB de RAM residente. A versão Python consumiu 3,02% e 21,66 MiB na mesma janela. [Medições do coletor e do comparador](rust/BENCHMARK.md)

| Módulo | Responsabilidade |
| --- | --- |
| Coletor Proton | Usar o coletor Rust validado para ler respostas integrais de inventário em modo somente leitura e emitir eventos de sincronização no login e quando o jogo enviar atualizações durante as transições |
| Núcleo e banco local | Armazenar catálogo, fontes, preços, inventário e eventos em SQLite com migrações e validação por versão |
| Sincronização de dados | Atualizar catálogo, drops, guias e mercado com cache, tentativas controladas e indicação de atualidade |
| Cálculo de rotas | Calcular completude, valor de estoque, tempo esperado e platina por hora com premissas inspecionáveis |
| Interface desktop | Implementar a janela principal em Rust com `egui` e `eframe`. O Inventário abre o perfil do item com dados de obtenção e cotações. O menu lateral também dá acesso a rotas, estatísticas e configurações |
| Sobreposição | Detectar a seleção de recompensas, resolver as opções pela base local e abrir o assistente em uma janela Rust. Compartilhar o catálogo, o inventário e o cache de preços com a janela principal |

O coletor publica uma atualização quando valida um documento de sincronização. A primeira captura estabelece a referência da sessão. As seguintes registram adições, reduções e alterações por item. A ingestão deve tolerar respostas duplicadas, eventos fora de ordem e reinício do jogo. A coleção, os guias já carregados e as últimas cotações ficam disponíveis a partir da base local.

## Fases de execução

1. **Base Rust e integração local.** Integrar o coletor e o comparador Rust já validados ao app, estabilizar o formato versionado de eventos e ampliar os testes no Proton para missões com ganhos e consumo de itens.
2. **Catálogo e obtenção.** Criar os importadores, completar as categorias do Inventário e mostrar peças, diagramas, requisitos e fontes no perfil do item.
3. **Mercado e avaliação.** Importar o catálogo negociável, mapear variantes e integrar as cotações ao perfil do item. Mostrar nas Estatísticas o valor estimado do estoque e a cobertura dos preços.
4. **Rotas de farm.** Ligar drops, requisitos, posse e mercado. Validar os cálculos com uma rota de obtenção de item e outra de platina por hora, incluindo conjuntos com peças compartilhadas.
5. **Assistente de recompensas e distribuição.** Começar pela medição do sinal em paralelo com o catálogo. Prototipar a janela, ligar a comparação ao inventário e ao cache de preços, validar no Steam com Proton e empacotar o aplicativo.

## Critérios de aceitação

- Ao receber uma sincronização válida durante o jogo, atualizar a grade e o estoque sem reiniciar o aplicativo.
- Cobrir as categorias da interface do jogo e dar visibilidade aos itens ainda sem classificação ou correspondência.
- Contabilizar o catálogo negociável do Warframe.market por item e variante, com estado de mapeamento e de cotação visível.
- Abrir o guia e, para itens negociáveis, as cotações em platina no perfil do item selecionado no Inventário. Mostrar fontes verificáveis e explicar o cálculo de tempo e platina por hora nas Rotas de farm.
- Exibir o mesmo estado de inventário na janela principal e na sobreposição. Ao abrir a seleção da fissura, alinhar o popup às opções corretas sem cobrir os controles do jogo. Medir a meta de latência com preços em cache e também sem rede.
- Testar o ciclo completo no Steam com Proton, com dados de teste para sincronização duplicada, troca de conta, item ausente, conjunto incompleto e cotação indisponível.
