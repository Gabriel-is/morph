/** A world of Morph's own in the page: the page's scripts can't change what runs there. */
export async function worldOf(page) {
  const cdp = await page.context().newCDPSession(page);
  const { frameTree } = await cdp.send('Page.getFrameTree');
  const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'dial' });
  return async (fn, ...args) => {
    const r = await cdp.send('Runtime.evaluate', { contextId: executionContextId, expression: `(${fn})(...${JSON.stringify(args)})`, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
}
